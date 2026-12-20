// Local-only comparison using the installed Java selector and pack archives.
// The additional application providers intentionally change execution settings.
import assert from "node:assert/strict";
import {copyFileSync, existsSync, mkdtempSync} from "node:fs";
import {dirname, join, resolve, delimiter} from "node:path";
import {exec, main, step, verify} from "../lib/run";
import {loadRun,key,subset} from "./lib/constructor-loop";
import {selectLanes} from "./lib/constructor-lanes";
import {attempts,compare,platformErrors} from "./lib/constructor-results";
import {mmtRoot} from "./mmt-oracle";

const root = resolve(import.meta.dir, "..");
const sha = (bytes: Uint8Array | string) => new Bun.CryptoHasher("sha256").update(bytes).digest("hex");
const lines = (s:string) => s.split(/\r?\n/).filter(Boolean);

await main("nested-replay", async args => {
  assert(args.length >= 2, "nested-replay.ts COMPLETE_BASELINE LANE [LANE ...]");
  const base = await loadRun(resolve(args[0]));
  assert(!base.focused, "requires a complete baseline");
  const selected = selectLanes(base.rows,base.errors,args.slice(1)).map(key);
  const before = subset(base,new Set(selected));
  const out = mkdtempSync(join(root,".runs","nested-"));
  console.log("Nested provider experiment", out);
  const libraries: string[] = [];
  let home = "";
  for (const line of lines(base.libraries)) {
    const [digest, path] = line.split("\t");
    assert.equal(sha(await Bun.file(path).bytes()),digest,"changed supporting library " + path);
    if (path.endsWith(".jar")) libraries.push(path);
    if (path.endsWith("java.base.jmod")) home = dirname(dirname(path));
  }
  assert(home && libraries.length, "missing JDK or supporting libraries");
  for (const name of ["inputs.tsv","libraries.tsv","declarations.tsv","enum.tsv","enum-values.txt",
    "enum.class","support-classes.txt","executable-enums.sha256","patched-game.tsv"]) {
    const source = join(base.dir,name);
    if (existsSync(source)) copyFileSync(source,join(out,name));
  }
  await Bun.write(join(out,"selected.tsv"),selected.join("\n")+"\n");
  const source = join(mmtRoot,"bench/oracle/parity/NestedSelection.java");
  const bin = (tool:string) => join(home,"bin",tool+(process.platform==="win32"?".exe":""));
  await step("select nested libraries with the installed NeoForge selector",async()=>{
    await exec([bin("javac"),"-proc:none","-cp",libraries.join(delimiter),"-d",out,source],{cwd:out});
    await exec([bin("java"),"-cp",[out,...libraries].join(delimiter),"NestedSelection",
      join(out,"inputs.tsv"),join(out,"nested")],{cwd:out});
  });
  const read = (name:string) => Bun.file(join(out,name)).text();
  const nested = await read("nested/selected.tsv");
  assert(lines(nested).length,"no providers selected");
  const guard = process.platform==="win32" ? ["python",join(root,"tools/constructor-job.py")] : [];
  await step("compare the selected callers with additional application providers",()=>exec([...guard,
    "cargo","test","--locked","-p","mchyper-server","--lib","--","--exact",
    "mod_be_ticker::constructor_probe::isolated_constructors","--ignored","--nocapture"],
    {cwd:root,inheritOutput:true,env:{MCHYPER_PROBE_DIR:out,MCHYPER_INTERPRET_PROBE:base.mode.interpreter?"1":"0",RUST_MIN_STACK:"33554432"}}));
  const output = await read("attempts.tsv");
  const rows = attempts(output,selected);
  const errors = await read("initializers.tsv");
  platformErrors(errors,rows);
  const diff = compare(before.rows,rows,{before:before.errors,after:errors});
  const {changed,...stats} = diff;
  await Bun.write(join(out,"experiment.json"),JSON.stringify({base:base.dir,mode:base.mode,
    nestedCount:lines(nested).length,nestedDigest:sha(nested),selectorSource:sha(await Bun.file(source).bytes()),
    attemptsDigest:sha(output),initializersDigest:sha(errors),diff},null,2));
  console.log("Additional providers",lines(nested).length,stats);
  for (const change of changed) console.log(change.jar, change.after);
  await verify("no lost callers or registrations in this subset",()=>!diff.returnToFailure && !diff.cleanLosses && !diff.callersWithRemovedWrites);
});
