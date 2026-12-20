// compute: coordinator — compare locally pinned classes before any execution.
import assert from "node:assert/strict";
import {join,resolve} from "node:path";
import {parseArgs} from "node:util";
import {patchedEnumCandidates} from "./lib/constructor-blockers";
import {loadRun} from "./lib/constructor-loop";
import {declarationLookup} from "./lib/constructor-results";

const {positionals,values} = parseArgs({allowPositionals:true,options:{replay:{type:"string"},local:{type:"boolean"}}});
assert(positionals.length===1 && (!values.local || values.replay),
  "patch-probe.ts RUN [--replay DEMAND [--local]]");
const run = await loadRun(resolve(positionals[0]));
const patch = run.mode.patch;
assert(!run.focused && patch && run.mode.enumDigest && run.mode.execution==="enums",
  "Requires a complete run with its own verified enum and patched game");
const [digest,game] = run.declarations.trimEnd().split("\t");
const transformed = (await Bun.file(join(run.dir,"enum.tsv")).text()).split("\t")[0];
const candidates = patchedEnumCandidates(run,
  declarationLookup(await Bun.file(game).bytes(),digest),
  declarationLookup(await Bun.file(patch.path).bytes(),patch.digest),
  new Set([...run.mode.support,transformed]));
console.log("Added public enum methods in the pinned patch",candidates);
if (values.replay) {
  assert(candidates.length,"No exact additional enum methods to test");
  const owners = new Set([...run.mode.support,...candidates.map(c=>c.owner)]);
  const result = Bun.spawnSync([process.execPath,join(import.meta.dir,"pack-blockers.ts"),values.replay,
    "--compare",run.dir,"--execute-enums","--enum-proof",run.dir,"--patched-game",patch.path,
    ...(values.local?["--local"]:[]), ...(run.mode.interpreter?["--interpreter"]:[]),
    ...[...owners].flatMap(o=>["--support-class",o]),
    ...candidates.flatMap(c=>["--match",c.error])],{stdout:"inherit",stderr:"inherit"});
  process.exitCode = result.exitCode ?? 1;
}
