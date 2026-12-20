// Read-only assignments for the same pinned constructor population.
import assert from "node:assert/strict";
import {parseArgs} from "node:util";
import {resolve} from "node:path";
import {key,loadRun,sameInputs,subset} from "./lib/constructor-loop";
import {laneReport, selectLanes} from "./lib/constructor-lanes";

const {values,positionals} = parseArgs({allowPositionals:true,options:{json:{type:"boolean"},lane:{type:"string",multiple:true}}});
assert(positionals.length === 1 || positionals.length === 2, "constructor-lanes.ts BASE [CURRENT [--lane NAME]...] [--json]");
const [base, current = base] = await Promise.all(positionals.map(dir => loadRun(resolve(dir))));
assert(!base.focused && current.focused === !!values.lane,"use a complete baseline and specify lanes only for a focused result");
sameInputs(base,current);
let before = {rows:base.rows,errors:base.errors};
if (values.lane) {
  assert.deepEqual(current.mode,base.mode,"changed settings for focused comparison");
  const selected = selectLanes(base.rows,base.errors,values.lane).map(key);
  assert.deepEqual(current.rows.map(key),selected,"replay does not cover the exact baseline lanes");
  before = subset(base,new Set(selected));
}
const report = laneReport(before,current);
if (values.json) console.log(JSON.stringify(report,null,2));
else {
  if (current.focused) console.log("Selected subset only");
  console.log("Baseline lane       Jars  Attempts  Clean now  Flagged jars");
  for (const [name, lane] of Object.entries(report))
    console.log(name.padEnd(18), String(lane.jars.length).padStart(5), String(lane.attempts).padStart(9),
      String(lane.clean).padStart(10), lane.losses.join(",") || "-");
  console.log("Unique jars",current.stats.attemptedJars.value,"of",current.stats.attemptedJars.total);
  if (JSON.stringify(base.mode) !== JSON.stringify(current.mode)) console.log("Execution settings differ");
}
if (Object.values(report).some(l => l.losses.length)) process.exitCode = 1;
