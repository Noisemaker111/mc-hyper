// compute: coordinator — combine local constructor observations, without executing mods.
import assert from "node:assert/strict";
import {resolve} from "node:path";
import {parseArgs} from "node:util";
import {loadRun} from "./lib/constructor-loop";
import {crossPackStops} from "./lib/pack-reuse";

const {positionals,values} = parseArgs({allowPositionals:true,options:{exact:{type:"boolean"},json:{type:"boolean"}}});
assert(positionals.length, "pack-stops.ts RUN [RUN ...] [--exact] [--json]");
const paths = positionals.map(dir=>resolve(dir));
assert(new Set(paths).size===paths.length,"Repeated constructor run");
const runs = await Promise.all(paths.map(loadRun));
const report = crossPackStops(runs);
if (values.json) {
  console.log(JSON.stringify({paths,...report},null,2));
} else {
  console.table(report.packs);
  console.log("Distinct archive hashes",report.distinct);
  if (values.exact) {
    console.log("Distinct archives, archives with only this observation, exact event, then jar IDs per run.");
    for (const group of report.exactStops)
      console.log(group.unique,group.sole,group.event,group.jars.map(ids=>ids.join(",")||"-").join(" | "));
  } else {
    console.log("Shared symptoms by distinct archives, then jar IDs per run. Groups overlap.");
    for (const group of report.ranked.filter(g=>g.unique>1))
      console.log(group.unique,group.symptom,group.jars.map(ids=>ids.join(",")||"-").join(" | "));
  }
}
