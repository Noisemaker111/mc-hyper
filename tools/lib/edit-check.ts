import {readFileSync, existsSync} from "node:fs";
import {createInterface} from "node:readline";
import {Readable} from "node:stream";
import {join} from "node:path";

export type Result = {code:number; output:string};
export type Phase = "passed" | "failed" | "inconsistent" | "blocked" | "superseded";
export type Verdict = {phase:Phase; message:string; runs:number};

// Check only literal declarations. Dynamic registrations still need the real loader.
export function runtimeContracts(sources: Map<string,string>) {
  const ids = new Map<number,string>(), methods = new Map<string,()=>string>();
  const errors:string[] = [], warnings:string[] = [];
  const type = String.raw`\[*(?:[BCDFIJSZ]|L[^.\s;\[()]+;)`;
  const descriptor = new RegExp("^\\((?:" + type + ")*\\)(?:" + type + "|V)$");
  for (const [path,text] of sources) {
    const src = text.split(/^#\[cfg\(test\)\]\s*mod tests\b/m,1)[0];
    const at = (i:number) => path + ":" + (1 + (src.slice(0,i).match(/\n/g)?.length ?? 0));
    const constants = /^[ \t]*(?:pub(?:\(\w+\))?\s+)?const ((?:SHIM_)?CLASS_\w+):\s*ClassId\s*=\s*ClassId\((\d+)\)/gm;
    for (const m of src.matchAll(constants)) {
      const n = Number(m[2]);
      if (ids.has(n)) errors.push(at(m.index!) + " " + m[1] + " reuses class ID " + n + " from " + ids.get(n));
      ids.set(n,m[1]);
    }
    const registrations = /^[ \t]*reg(?:_ctx)?\(\s*loader,\s*&?state,\s*(?:&mut\s+)?count,\s*"([^"]+)",\s*"([^"]+)",\s*"([^"]*)"/gm;
    for (const m of src.matchAll(registrations)) {
      const [,owner,method,desc] = m;
      const key = owner + "." + method + desc;
      if (!descriptor.test(desc) || (method === "<init>" && !desc.endsWith(")V")))
        errors.push(at(m.index!) + " invalid JVM method descriptor for " + key);
      const previous = methods.get(key);
      if (previous) warnings.push(at(m.index!) + " duplicate binding " + key + " also at " + previous());
      // Delay line counting until there is a finding.
      methods.set(key,()=>at(m.index!));
    }
  }
  return {ids:ids.size, methods:methods.size, errors, warnings};
}

export function relevant(file:string) {
  return /^(?:Cargo\.(?:toml|lock)|package\.json|crates\/mchyper-[\w-]+\/.+\.(?:rs|toml|tsv)|(?:lib|tools)\/.+\.(?:ts|mjs))$/.test(file);
}

// Keep a union until a current run passes. An edit in a second crate cannot
// erase an unresolved failure in the first, even across a failed build.
export class Changes {
  files = new Set<string>();
  version = 0;
  add(file:string) {
    if (!relevant(file)) return false;
    this.files.add(file);
    this.version++;
    return true;
  }
  snapshot() {
    const version = this.version;
    const current = () => version === this.version;
    return {current, files:[...this.files].sort(), clear:()=>{if (current()) this.files.clear();}};
  }
}

// Ignore duplicate notifications for a save. A changed file invalidates
// in-flight results immediately, before the next group is scheduled.
export async function watchEdits(root:string, changes:Changes, notify:()=>void, failed:(e:Error)=>void) {
  const digests=new Map<string,string>();
  let queued=false,closed=false;
  const onEdit=(file:string)=>{
    if (closed || !relevant(file)) return;
    let hash;
    try { hash = new Bun.CryptoHasher("sha256").update(readFileSync(join(root,file))).digest("hex"); }
    catch { hash = "unreadable"; }
    if (digests.get(file)===hash) return;
    digests.set(file,hash);
    changes.add(file);
    if (queued) return;
    queued=true;
    setImmediate(()=>{ queued=false; if (!closed) notify(); });
  };
  const child=Bun.spawn(["node",join(import.meta.dir,"edit-events.mjs")],{
    cwd:root,windowsHide:true,stdin:"pipe",stdout:"pipe",stderr:"inherit",
  });
  const ready=Promise.withResolvers<void>();
  const lines=createInterface({input:Readable.fromWeb(child.stdout)});
  lines.on("line",line=>{
    if (line==="ready") ready.resolve();
    else onEdit(JSON.parse(line));
  });
  let started=false;
  void child.exited.then(code=>{
    if (closed) return;
    const error=new Error("File monitor exited with code "+code);
    if (started) failed(error); else ready.reject(error);
  });
  await ready.promise;
  started=true;
  return async ()=>{
    closed=true;
    await child.stdin.end();
    await child.exited; // Windows holds the working directory until process exit.
  };
}

export function plan(root:string, files:string[]) {
  const packages = new Set<string>(), integration = new Set<string>();
  let tools = false;
  for (const path of files) {
    if (path.startsWith("tools/") || path === "package.json" || path.startsWith("lib/")) tools = true;
    const crate = /^crates\/(mchyper-[\w-]+)\//.exec(path)?.[1];
    if (crate && existsSync(join(root,"crates",crate,"src/lib.rs"))) {
      packages.add(crate);
      const name = /\/tests\/([\w-]+)(?:\.rs$|\/)/.exec(path)?.[1];
      if (name && existsSync(join(root,"crates",crate,"tests",name+".rs"))) integration.add(crate+"/"+name);
    }
    if (path === "Cargo.toml" || path === "Cargo.lock") {
      for (const dir of new Bun.Glob("crates/mchyper-*/src/lib.rs").scanSync({cwd:root}))
        packages.add(dir.replaceAll("\\","/").split("/")[1]);
    }
  }
  const jobs:string[][] = [];
  if (tools) {
    const script = JSON.parse(readFileSync(join(root,"package.json"),"utf8")).scripts["test:fast"];
    jobs.push(["bun","run","test:fast"]);
    const extra = files.filter(f=>f.endsWith(".test.ts") && existsSync(join(root,f)) && !script.split(/\s+/).includes(f));
    // A bare path is a substring filter in Bun. For example, lib/run.test.ts
    // also runs tools/lib/run.test.ts, including its deliberate hang tests.
    if (extra.length) jobs.push(["bun","test",...extra.map(f=>"./"+f)]);
  }
  if (packages.size) jobs.push(["cargo","test","--locked",...[...packages].sort().flatMap(p=>["-p",p]),"--lib","--no-fail-fast"]);
  for (const entry of [...integration].sort()) {
    const [pkg,name] = entry.split("/");
    jobs.push(["cargo","test","--locked","-p",pkg,"--test",name]);
  }
  return jobs;
}

// Compare explicit test failures only. Never retry a compiler or infrastructure
// failure as if it were a flaky assertion, or turn a retry into a green check.
export function outcome(result: Result) {
  const text = result.output.replace(/\x1b\[[\d;]+m/g,"").replaceAll("\r","");
  const names = [...new Set([...text.matchAll(/^(?:test (.+?) \.\.\. FAILED|\(fail\) (.+?)(?: \[[\d.]+ms\])?)$/gm)]
    .map(m=>m[1]??m[2]))].sort();
  const counts = [...text.matchAll(/^(?:test result: ok\. |[ \t]*)(\d+) pass(?:ed;|$)/gm)].map(m=>Number(m[1]));
  const passed = counts.reduce((a,b)=>a+b,0);
  const failure = text.split("\n").find(line=>/^(?:error(?:\[|:)|.*panicked at |.*assertion .*failed)/.test(line));
  const message = (failure ?? text.trim().split("\n").at(-1) ?? "").slice(0,250);
  if (result.code === 0 && !names.length && passed > 0 && counts.every(n=>n>0))
    return {phase:"passed",message:passed+" tests passed",signature:""} as const;
  if (result.code !== 0 && names.length)
    return {phase:"failed",message:names.slice(0,3).join(", ")+" "+message,signature:names.join("\n")} as const;
  return {phase:"blocked",message:"exit "+result.code+", no verified test result: "+message,signature:""} as const;
}

export async function confirm(run:()=>Promise<Result>, current:()=>boolean):Promise<Verdict> {
  const stale = (runs:number):Verdict => ({phase:"superseded",message:"sources changed",runs});
  const first = outcome(await run());
  if (!current()) return stale(1);
  if (first.phase !== "failed") return {phase:first.phase,message:first.message,runs:1};
  const second = outcome(await run());
  if (!current()) return stale(2);
  if (second.phase === "blocked") return {phase:"blocked",message:first.message+" / "+second.message,runs:2};
  if (first.signature !== second.signature)
    return {phase:"inconsistent",message:first.message+" / "+second.message,runs:2};
  return {phase:"failed",message:first.message+" (same tests failed twice)",runs:2};
}

export function sourceFiles(root:string) {
  const files = new Map<string,string>();
  for (const path of new Bun.Glob("crates/mchyper-jvmrt/src/**/*.rs").scanSync({cwd:root}))
    files.set(path.replaceAll("\\","/"),readFileSync(join(root,path),"utf8"));
  return files;
}
