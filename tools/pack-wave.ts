// compute: coordinator — run one writer at a time, or compare saved runs only.
import assert from "node:assert/strict";
import {mkdtempSync} from "node:fs";
import {join,resolve} from "node:path";
import {parseArgs} from "node:util";
import {loadRun} from "./lib/constructor-loop";
import {freezeConstructorProbe} from "./lib/constructor-pool";
import {compareWave} from "./lib/pack-wave";

const {positionals,values} = parseArgs({allowPositionals:true,options:{
  "add-support":{type:"string",multiple:true},
  "server-install":{type:"string",multiple:true},
  "provider-experiment":{type:"boolean"},run:{type:"boolean"},local:{type:"boolean"},"require-clean":{type:"boolean"},
}});
assert(positionals.length && positionals.length%2===0 && (!values.local || values.run) &&
    (!values["add-support"] || values.run && values["provider-experiment"] && !values["server-install"]) &&
    (!values["server-install"] || values.run && values["provider-experiment"]),
  "pack-wave.ts [--require-clean] [--provider-experiment] BASE CURRENT ... | --run [--local] [--provider-experiment [--server-install BASE=ROOT | --add-support CLASS ...]] BASE INDEX ...");
const root = resolve(import.meta.dir,"..");
const planned = [];
const seen = new Set<string>();
for (let i=0;i<positionals.length;i+=2) {
  const before = await loadRun(resolve(positionals[i]));
  const input = resolve(positionals[i+1]);
  assert(!before.focused && !seen.has(before.dir),"Expected distinct complete baselines");
  seen.add(before.dir);
  assert.equal(await Bun.file(join(input,"inputs.tsv")).text(),before.inputs,"Mismatched manifest for "+before.dir);
  planned.push({before,input});
}
const installs = new Map<string,string>();
for (const binding of values["server-install"] ?? []) {
  const at=binding.indexOf("=");
  assert(at>0 && at<binding.length-1,"Expected BASE=ROOT");
  const base=resolve(binding.slice(0,at));
  assert(seen.has(base) && !installs.has(base),"Unknown or duplicate baseline "+base);
  installs.set(base,resolve(binding.slice(at+1)));
}
const out = mkdtempSync(join(root,".runs","wave-"));
console.log("Evidence",out);
const binary = values.run && values.local ? await freezeConstructorProbe(out) : undefined;
if (binary) console.log("Frozen constructor executable",binary.digest);
const pairs = [];
for (const [i,{before,input}] of planned.entries()) {
  let current = input;
  if (values.run) {
    const log = join(out,i+".log");
    console.log("Running",before.dir,"log",log);
    const mode=values["add-support"]?.flatMap(owner=>["--add-support",owner]) ??
      (values["provider-experiment"] ? ["--extend-providers"] : ["--same-mode"]);
    const install=installs.get(before.dir);
    if (install) mode.push("--server-install",install);
    const job = Bun.spawn([process.execPath,join(import.meta.dir,"pack-blockers.ts"),input,
      "--compare",before.dir,...mode,...(values.local?["--local"]:[]),
      ...(binary?["--probe-binary",binary.path]:[])],
      {cwd:root,stdout:Bun.file(log),stderr:"inherit"});
    assert.equal(await job.exited,0,"Constructor execution failed, see "+log);
    const text = await Bun.file(log).text();
    const name = /^Evidence (constructors-[\w-]+)\s*$/m.exec(text)?.[1];
    assert(name,"Missing completed evidence in "+log);
    current = join(root,".runs",name);
  }
  const after = await loadRun(current);
  if (values.run) assert(after.probeBinary, "Missing constructor executable fingerprint for " + current);
  if (binary) assert.equal(after.probeBinary,binary.digest,"Constructor executable changed in " + current);
  pairs.push({before,after});
  console.log("Compared",before.dir,"to",after.dir);
}
const report = compareWave(pairs,values["provider-experiment"]);
if (report.providerExperiment) console.log("Changed providers. Keep these results separate from unchanged settings.");
await Bun.write(join(out,"report.json"),JSON.stringify(report,null,2));
console.table(report.current.packs);
console.log("Distinct archives",report.current.distinct);
console.log("Changes by hash",Object.fromEntries(Object.entries(report.changes).map(([k,v])=>[k,v.length])));
console.table(report.controls.map(({rows,initializerChanges,...totals})=>totals));
console.log("No losses",report.noLoss,"Clean startup across attempted jars",report.allClean);
if (!report.noLoss || (values["require-clean"] && !report.allClean)) process.exitCode=3;
