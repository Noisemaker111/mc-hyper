// compute: coordinator — compare local observations and pinned game archives.
import assert from "node:assert/strict";
import {parseArgs} from "node:util";
import {loadRun,sameInputs} from "./lib/constructor-loop";
import {declarationLookup} from "./lib/constructor-results";
import {blockerReport} from "./lib/constructor-blockers";

const {values,positionals} = parseArgs({allowPositionals:true,options:{json:{type:"boolean"}}});
assert(positionals.length===2,"constructor-blockers.ts BASE CURRENT [--json]");
const [a,b] = await Promise.all(positionals.map(loadRun));
assert(!a.focused && !b.focused,"requires complete runs");
sameInputs(a,b);
assert.deepEqual(a.mode,b.mode,"execution settings differ");
const [digest,path] = b.declarations.trimEnd().split("\t");
assert(path,"missing game declarations");
const patch = b.mode.patch;
const report = blockerReport(a,b,declarationLookup(await Bun.file(path).bytes(),digest),
  patch && declarationLookup(await Bun.file(patch.path).bytes(),patch.digest));
if (values.json) console.log(JSON.stringify(report,null,2));
else {
  console.log("Original failing jars and controls",report.totals);
  console.log("Shared direct declarations, with overlapping jar IDs");
  for (const d of report.dependencies.filter(d=>d.jars.length>1))
    console.log(d.jars.length,d.signature,d.jars.join(","));
}
const {lostCleanCalls,lostReturns,missingWriters} = report.totals;
if (lostCleanCalls || lostReturns || missingWriters) process.exitCode=1;
