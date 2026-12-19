// Command: `bun run edit-check --watch` — Check saved Rust and tool edits. Use --lint-only for source checks without builds.
import {closeSync,existsSync,openSync,readFileSync,renameSync,watch,writeFileSync} from "node:fs";
import {join,relative,resolve} from "node:path";
import {parseArgs} from "node:util";
import {main,need,onCleanup,verify} from "../lib/run";
import {which} from "./lib/machine";
import {Changes, confirm, plan, runtimeContracts, sourceFiles, watchEdits} from "./lib/edit-check";

const root = resolve(import.meta.dir,"..");
const {values,positionals} = parseArgs({allowPositionals:true,options:{
  watch:{type:"boolean"}, "lint-only":{type:"boolean"}, help:{type:"boolean"},
  status:{type:"boolean"},stop:{type:"boolean"},
}});
if (values.help) {
  console.log("bun run edit-check [--watch] [--lint-only] [crates/...rs tools/...ts ...]");
  console.log("Save to trigger. Without paths a one-shot checks JVM runtime library tests. Reports under .runs/edit-check*.");
  console.log("Use --status or --stop for the monitor in this checkout.");
  process.exit(0);
}
const name = values.watch || values.status || values.stop ? "edit-check-watch" : "edit-check";
const dir = join(root,".runs",name);
if (values.status || values.stop) {
  const pidFile=join(dir,"pid");
  if (!existsSync(pidFile)) {console.error("No active monitor in "+root);process.exit(2);}
  const pid=Number(readFileSync(pidFile,"utf8"));
  if (!Number.isSafeInteger(pid) || pid<=0) throw Error("Invalid monitor PID");
  process.kill(pid,0);
  if (values.stop) writeFileSync(join(dir,"stop-"+pid),"stop");
  else {
    const last=JSON.parse(readFileSync(join(dir,"latest.json"),"utf8"));
    if (last.pid!==pid) throw Error("Monitor starting. No current report yet.");
    console.log(JSON.stringify(last));
    process.exit(last.phase==="passed"?0:1);
  }
  process.exit(0);
}
const changes = new Changes();
const ts = new Bun.Transpiler({loader:"ts"});
const slash = (p:string) => p.replaceAll("\\","/");
let active:ReturnType<typeof Bun.spawn> | undefined;

function publish(phase:string,files:string[],message:string,ms:number) {
  const data = {pid:process.pid,phase,files,message,ms:Math.round(ms),at:new Date().toISOString()};
  writeFileSync(join(dir,"latest.tmp"),JSON.stringify(data)+"\n");
  renameSync(join(dir,"latest.tmp"),join(dir,"latest.json"));
  console.log(`[${phase} ${data.ms}ms] ${message}`);
}

function syntax(files:string[]) {
  for (const file of files) {
    if (!existsSync(file)) continue; // Deletions still require a build.
    if (/\.(ts|mjs)$/.test(file)) ts.transformSync(readFileSync(file,"utf8"));
    if (file.endsWith(".rs")) {
      const parse = Bun.spawnSync(["rustfmt","--edition","2024","--emit","stdout","--config","skip_children=true",file],
        {windowsHide:true,stdout:"ignore",stderr:"pipe"});
      if (!parse.success) throw Error(parse.stderr.toString().slice(0,500) || file+": rustfmt failed");
    }
  }
}

async function test(argv:string[], log:string) {
  const compute = which("compute");
  const cmd = compute ? [compute,"--",...argv] : argv;
  // Do not wait on descendants that inherited a pipe after Cargo exited.
  const path = join(dir,log);
  const fd = openSync(path,"w");
  const start = performance.now();
  const pulse = setInterval(()=>console.log("[running] "+argv.join(" ")+" "+Math.round((performance.now()-start)/1000)+"s"),15000);
  try {
    active = Bun.spawn(cmd,{windowsHide:true,stdin:"ignore",stdout:fd,stderr:fd});
    const code=await active.exited;
    return {code,output:readFileSync(path,"utf8")};
  } finally { closeSync(fd); clearInterval(pulse); active=undefined; }
}

let busy=false,lastWarnings="";
async function check() {
  const {files,current,clear}=changes.snapshot();
  const start=performance.now();
  const report=(phase:string,message:string)=>{if (current()) publish(phase,files,message,performance.now()-start);};
  try {
    const source=runtimeContracts(sourceFiles(root));
    if (source.errors.length) {report("failed",source.errors.slice(0,3).join("\n"));return false;}
    const msg = source.ids+" class IDs, "+source.methods+" literal bindings, "+source.warnings.length+" warnings";
    const warnings=source.warnings.join("\n");
    if (warnings && warnings!==lastWarnings) console.warn(warnings);
    lastWarnings=warnings;
    report("bindings",msg);
    try { syntax(files); } catch(e) {report("failed",String(e).slice(0,500));return false;}
    const jobs=plan(root,files);
    if (values["lint-only"] || !files.length) {
      report("source-only",msg+" (no behavior tests)");
      clear();
      return true;
    }
    if (!jobs.length) { report("blocked","No applicable suite");return false; }
    report("testing",msg);
    if (busy) return false; // The current build will drain this edit.
    busy=true;
    try {
      const results:string[]=[];
      for (const [i,argv] of jobs.entries()) {
        let pass=0;
        const result=await confirm(async()=>{
          const log="job-"+i+"-"+(++pass)+".log";
          report("testing",argv.join(" ")+" -> "+log);
          return test(argv,log);
        },current);
        if (!current()) return false;
        if (result.phase !== "passed") {
          report(result.phase,result.message+" (see "+dir+"/job-"+i+"-*.log)");
          return false;
        }
        results.push(result.message);
      }
      report("passed",results.join(", "));
      clear();
      return true;
    } finally {
      busy=false;
      if (!current()) queueMicrotask(()=>void check());
    }
  } catch (e) {
    report("blocked",String(e).slice(0,500));
    return false;
  }
}

main(name, async()=>{
  await need("server checkout",()=>resolve(process.cwd())===root);
  for (const p of positionals) {
    const file=slash(relative(root,resolve(p)));
    await need(file,()=>existsSync(file) && changes.add(file));
  }
  if (!values.watch) {
    if (!changes.files.size) changes.add("crates/mchyper-jvmrt/src/lib.rs");
    const ok=await check();
    await verify("requested checks finished",()=>ok);
    return;
  }
  const monitor=Promise.withResolvers<void>();
  const stopFile="stop-"+process.pid;
  const control=watch(dir,(_,file)=>{if (file===stopFile && existsSync(join(dir,stopFile))) monitor.resolve();});
  onCleanup(()=>control.close());
  onCleanup(await watchEdits(root,changes,()=>void check(),monitor.reject));
  onCleanup(()=>{active?.kill();publish("stopped",[],"Watcher stopped",0);});
  console.log("Watching MC Hyper edits in "+root);
  void check();
  await monitor.promise;
  await verify("stop requested for this monitor",()=>existsSync(join(dir,stopFile)));
});
