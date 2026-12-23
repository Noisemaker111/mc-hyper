import {readFileSync, existsSync} from "node:fs";
import {createInterface} from "node:readline";
import {Readable} from "node:stream";
import {join} from "node:path";
import {which} from "./machine";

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

// Prefer the native Blood `edit-watch --events` binary (~5 MB) when installed,
// falling back to Node `edit-events.mjs` (~110 MB) when absent or when EDIT_WATCH_RUNTIME=node.
export function watcherCommand(root:string):string[] {
  const runtime = (process.env.EDIT_WATCH_RUNTIME ?? "").toLowerCase();
  if (runtime !== "node") {
    const native = which("edit-watch");
    if (native) return [native, "--events", "--root", root];
  }
  return ["node", join(import.meta.dir, "edit-events.mjs")];
}

// Ignore duplicate notifications for a save. A changed file invalidates
// in-flight results immediately, before the next group is scheduled.
export async function watchEdits(root:string, changes:Changes, notify:()=>void, failed:(e:Error)=>void) {
  const digests=new Map<string,string>();
  let queued=false,closed=false;
  const files=()=>["crates/**/*","lib/**/*","tools/**/*","Cargo.toml","Cargo.lock","package.json"]
    .flatMap(pattern=>[...new Bun.Glob(pattern).scanSync({cwd:root,onlyFiles:true})])
    .map(f=>f.replaceAll("\\","/")).filter(relevant);
  const digest=(file:string)=>{
    try { return Bun.SHA256.hash(readFileSync(join(root,file)),"hex"); }
    catch { return "unreadable"; }
  };
  // Windows can send a change notification for an untouched file. Without
  // an initial value the first notification always looked like a save.
  for (const file of files()) digests.set(file,digest(file));
  const onEdit=(file:string)=>{
    if (closed || !relevant(file)) return;
    const hash=digest(file);
    if (digests.get(file)===hash) return;
    digests.set(file,hash);
    changes.add(file);
    if (queued) return;
    queued=true;
    setImmediate(()=>{ queued=false; if (!closed) notify(); });
  };
  const child=Bun.spawn(watcherCommand(root),{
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
  // Cover creations, deletions and edits between the scan and watcher setup.
  for (const file of new Set([...digests.keys(),...files()])) onEdit(file);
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
  // These tools have small, self-contained tests. Unknown files and shared
  // infrastructure still select the complete suite, including Git and servers.
  const local = new Set(["./tools/lib/lint.test.ts"]);
  const isolated = tools && files.every(file=>{
    const name=/^tools\/(?:lib\/)?(constructor-loop|constructor-results|pack-blockers|edit-check|inspect-code)(?:\.test)?\.ts$/.exec(file)?.[1];
    if (!name || !existsSync(join(root,file))) return false;
    const suites = name.startsWith("constructor-") || name==="pack-blockers" ?
      ["constructor-loop","constructor-results"] : [name];
    for (const suite of suites) local.add("./tools/lib/"+suite+".test.ts");
    return true;
  });
  if (isolated && [...local].every(file=>existsSync(join(root,file)))) {
    jobs.push([process.execPath,"test",...local]);
  } else if (tools) {
    const script = JSON.parse(readFileSync(join(root,"package.json"),"utf8")).scripts["test:fast"];
    jobs.push(["bun","run","test:fast"]);
    const covered = new Set(script.split(/\s+/).map(f=>f.replace(/^\.\//,"")));
    const extra = files.filter(f=>f.endsWith(".test.ts") && existsSync(join(root,f)) && !covered.has(f));
    // A bare path is a substring filter in Bun. For example, lib/run.test.ts
    // also runs tools/lib/run.test.ts, including its deliberate hang tests.
    if (extra.length) jobs.push(["bun","test",...extra.map(f=>"./"+f)]);
  }
  if (packages.size) jobs.push(["cargo","test","--locked",...[...packages].sort().flatMap(p=>["-p",p]),"--lib","--no-fail-fast"]);
  for (const entry of [...integration].sort()) {
    const [pkg,name] = entry.split("/");
    // Include captured diagnostics even when the test only checks accounting.
    jobs.push(["cargo","test","--locked","-p",pkg,"--test",name,"--","--show-output"]);
  }
  return jobs;
}

// Compare explicit test failures only. Never retry a compiler or infrastructure
// failure as if it were a flaky assertion, or turn a retry into a green check.
export function outcome(result: Result, requireReal = false) {
  // compute prefixes each line of a routed job with its elapsed time ("[+ 26.8s] ").
  const text = result.output.replace(/\x1b\[[\d;]+m/g,"").replaceAll("\r","").replace(/^\[\+\s*[\d.]+s\] /gm,"");
  const names = [...new Set([...text.matchAll(/^(?:test (.+?) \.\.\. FAILED|\(fail\) (.+?)(?: \[[\d.]+ms\])?)$/gm)]
    .map(m=>m[1]??m[2]))].sort();
  const counts = [...text.matchAll(/^(?:test result: ok\. |[ \t]*)(\d+) pass(?:ed;|$)/gm)].map(m=>Number(m[1]));
  const passed = counts.reduce((a,b)=>a+b,0);
  const failure = text.split("\n").find(line=>/^(?:error(?:\[|:)|.*panicked at |.*assertion .*failed)/.test(line));
  const message = (failure ?? text.trim().split("\n").at(-1) ?? "").slice(0,250);
  const aborted = text.match(/^(?:.*(?:overflowed its stack|memory allocation of \d+ bytes failed)|compute: (?:stop requested|exit 130\b)|fatal runtime error:).*$/mi);
  if (aborted || [130,137,143].includes(result.code))
    return {phase:"blocked",message:[aborted?.[0].trim().slice(0,180) ?? "Interrupted", "exit "+result.code,
      ...names.slice(0,3)].join(" / "),signature:""} as const;
  if (result.code === 0) {
    const masked = text.match(/^(?:test result: FAILED\.|[ \t]*[1-9]\d* fail$|error\[E\d+\]:|error: could not compile |rg: .*\(os error \d+\)|.*summary [\w-]+: FAILED \(exit \d+\)|Traceback \(most recent call last\):|\s*\| Cannot find path ).*$/m);
    if (masked) return {phase:"blocked",message:"Failure despite exit 0: "+masked[0].trim().slice(0,250),signature:""} as const;
    const missing = text.match(/^.*(?:command not found|is not recognized as (?:a|the) name|failed to spawn.*ENOENT|being used by another process).*$/mi);
    if (missing) return {phase:"blocked",message:"Tool error despite exit 0: "+missing[0].slice(0,200),signature:""} as const;
    const gaps = new Set<string>();
    const layouts = [...text.matchAll(/^real .*?block-state materialization: clinits=(\d+)\/(\d+)/gm)];
    for (const layout of layouts)
      if (!Number(layout[2]) || layout[1] !== layout[2])
        gaps.add("Block layout initialization "+layout[1]+"/"+layout[2]);
    const suppliers = text.match(/^materialize .*?supplier\.get\(\) -> .*?Err\(.*$/gm) ?? [];
    if (suppliers.length) gaps.add("Supplier errors "+suppliers.length+" "+suppliers[0].slice(0,200));
    // The two real-jar probes run independently. Never let a clean server
    // reply mask a failing direct callback in the same capture.
    let directSeen=false;
    for (const line of text.matchAll(/^real mod jar direct tick:[^\n]*/gm)) {
      const counts = /registered=(\d+) ok=(\d+) fail=(\d+)\b/.exec(line[0]);
      if (!counts) {gaps.add("Incomplete direct tick counts");continue;}
      directSeen=true;
      if (!Number(counts[1]) || counts[1] !== counts[2] || Number(counts[3]))
        gaps.add("Real jar direct ticks "+counts[2]+"/"+counts[1]+" succeeded");
    }
    // The wire response can start with a line break and binary NBT framing.
    let ticksSeen=false;
    for (const reply of text.matchAll(/^real mod \/mods reply:[ \t]*\n?([^\n]*)/gm)) {
      const counts = /\[MC Hyper\] \/mods: .*?\bok=(\d+) fail=(\d+)/.exec(reply[1]);
      if (!counts) {gaps.add("Incomplete real jar tick counts");continue;}
      const ok=Number(counts[1]), failed=Number(counts[2]);
      if (!ok || failed) gaps.add("Real jar server ticks "+ok+"/"+(ok+failed)+" succeeded");
      ticksSeen=true;
    }
    if (requireReal && (!directSeen || !ticksSeen || !layouts.length || /^(?:SKIP real\b|SKIP real_|skipping real )/m.test(text)))
      gaps.add("Missing real jar tick or layout evidence");
    if (gaps.size) return {phase:"blocked",message:[...gaps].join(" / "),signature:""} as const;
  }
  if (result.code === 0 && !names.length && passed > 0 && counts.every(n=>n>0)) {
    const skipped = text.match(/^(?:SKIP |skipping real )[^\n]+/gm);
    return {phase:"passed",message:passed+" tests passed"+(skipped ? ", "+skipped.length+" probes skipped ("+skipped[0].slice(0,120)+")" : ""),signature:""} as const;
  }
  if (result.code !== 0 && names.length)
    return {phase:"failed",message:names.slice(0,3).join(", ")+" "+message,signature:names.join("\n")} as const;
  return {phase:"blocked",message:"exit "+result.code+", no verified test result: "+message,signature:""} as const;
}

// Preserve recorded launcher failures. A log with no recorded exit can
// establish observations only, never the success of the original launcher.
export function inspectLog(output:string, requireReal=false) {
  const exits=[...output.matchAll(/^compute: exit (-?\d+)\b/gm)].map(m=>Number(m[1]));
  const code=exits.find(n=>n!==0) ?? 0;
  const result=outcome({code,output},requireReal);
  return {...result, recordedExit:exits.length ? code : undefined};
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
