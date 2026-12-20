// compute: coordinator — combine local constructor observations, without executing mods.
import assert from "node:assert/strict";
import {resolve} from "node:path";
import {parseArgs} from "node:util";
import {loadRun} from "./lib/constructor-loop";
import {crossPackStops, firstPackStops} from "./lib/pack-reuse";

const {positionals,values} = parseArgs({allowPositionals:true,options:{
  exact:{type:"boolean"},first:{type:"boolean"},plan:{type:"boolean"},json:{type:"boolean"},
}});
assert(positionals.length && [values.exact,values.first,values.plan].filter(Boolean).length<=1,
  "pack-stops.ts RUN [RUN ...] [--exact | --first | --plan] [--json]");
const paths = positionals.map(dir=>resolve(dir));
assert(new Set(paths).size===paths.length,"Repeated constructor run");
const runs = await Promise.all(paths.map(loadRun));
if (values.first) {
  const report = firstPackStops(runs);
  if (values.json) {
    console.log(JSON.stringify({paths,...report},null,2));
  } else {
    console.log(`${report.failed} distinct failing archives, ${report.withInitializer} with a recorded initializer error.`);
    console.log("First recorded error per caller, distinct archives, and jar IDs per run.");
    for (const group of report.ranked.filter(g=>g.unique>1))
      console.log(group.unique,group.event,group.jars.map(ids=>ids.join(",")||"-").join(" | "));
  }
  process.exit(0);
}
const report = crossPackStops(runs, values.plan);
if (values.json) {
  console.log(JSON.stringify({paths,...report},null,2));
} else {
  console.table(report.packs);
  console.log("Distinct archive hashes",report.distinct);
  if (report.plan) {
    console.log("Affected / newly affected / all observations covered / remaining failures by candidate. Replays can expose later failures.");
    for (const group of report.plan.groups.slice(0,12))
      console.log(`${group.affected} / ${group.newlyAffected} / ${group.allObservedCovered} / ${group.stillOpen}  ${group.symptom}`);
    console.log("Use --plan --json for every archive, entrypoint, initializer and shared symptom.");
  } else if (values.exact) {
    console.log("Distinct archives, archives with only this observation, exact event, then jar IDs per run.");
    for (const group of report.exactStops)
      console.log(group.unique,group.sole,group.event,group.jars.map(ids=>ids.join(",")||"-").join(" | "));
  } else {
    console.log("Shared symptoms by distinct archives, then jar IDs per run. Groups overlap.");
    for (const group of report.ranked.filter(g=>g.unique>1))
      console.log(group.unique,group.symptom,group.jars.map(ids=>ids.join(",")||"-").join(" | "));
  }
  if (!values.json) {
    console.log("Supplemental rollups (distinct failing archives; groups overlap; not causation).");
    for (const r of report.rollups) {
      const init = r.alsoRecordedInitializerErrors.unique;
      const initNote = init ? `; ${init}/${r.unique} also recorded initializer errors (same archive, available order)` : "";
      console.log(`${r.unique}/${r.of}  ${r.name}${initNote}`);
      console.log(`  predicate: ${r.predicate}`);
    }
  }
}
