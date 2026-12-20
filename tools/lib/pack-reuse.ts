import assert from "node:assert/strict";
import {partition} from "./constructor-lanes";
import {family as errorFamily, type Attempt} from "./constructor-results";

// Only compare inputs using the same naming namespace. Do not collapse overloads
// or treat a registered shim (or a previously seen reference) as execution.
function family(target: string) {
  if (target.startsWith("net/minecraft/")) return "game";
  if (target.startsWith("net/neoforged/")) return "neoforge";
  if (/^(java|javax|jdk|sun)\//.test(target)) return "java";
}

function archives(manifest: string) {
  const entries = new Map<string, string>();
  for (const line of manifest.trimEnd().split(/\r?\n/)) {
    const [id, hash, path, extra] = line.split("\t");
    assert(+id === entries.size + 1 && /^[0-9a-f]{64}$/.test(hash) && path && extra === undefined && !entries.has(hash),
      "Invalid or duplicate archive");
    entries.set(hash, path);
  }
  return entries;
}

export function splitInputs(base: string, next: string) {
  const previous = archives(base), current = archives(next);
  const novel = [...current].filter(([hash]) => !previous.has(hash));
  return {base:previous.size, next:current.size, identical:current.size - novel.length, novel};
}

type Evidence = {inputs:string, rows:Attempt[], errors:string, focused:boolean};

// One archive may fail at several entrypoints or be clean in one environment
// and fail in another. Retain all observations but count its bytes just once.
export function crossPackStops(runs:Evidence[]) {
  const all = new Set<string>(), tried = new Set<string>(), failed = new Set<string>(), clean = new Set<string>();
  // Preserve descriptors and phase. A single archive may expose several
  // errors, or the same error in more than one environment.
  const byHash = new Map<string,Set<string>>();
  const exact = new Map<string,{hashes:Set<string>,byPack:Set<number>[]}>();
  const groups = new Map<string, {hashes:Set<string>, byPack:Set<number>[], stops:Set<string>}>();
  const packs = runs.map((run, i)=>{
    assert(!run.focused, "Use unfiltered runs");
    const hashes = [...archives(run.inputs).keys()];
    const jars = partition(run.rows,run.errors);
    let passed = 0, withInitializerErrors = 0;
    for (const hash of hashes) all.add(hash);
    for (const [jar, work] of jars) {
      const hash = hashes[jar-1];
      assert(hash, "Unknown jar in observation");
      tried.add(hash);
      if (work.initializers.length) withInitializerErrors++;
      if (work.lane === "clean") {
        clean.add(hash);
        passed++;
        continue;
      }
      failed.add(hash);
      // Include hidden initialization errors even if the entrypoint later
      // stops elsewhere. Keep them separate from the terminal observation.
      const observations = [...work.terminal.map(stop=>({stop,prefix:""})),
        ...work.initializers.map(stop=>({stop,prefix:"initializer: "}))];
      for (const {stop,prefix} of observations) {
        const event = prefix + stop;
        if (!byHash.has(hash)) byHash.set(hash,new Set());
        byHash.get(hash)!.add(event);
        if (!exact.has(event)) exact.set(event,{hashes:new Set(),byPack:runs.map(()=>new Set())});
        const record = exact.get(event)!;
        record.hashes.add(hash);
        record.byPack[i].add(jar);
        const key = prefix + errorFamily(stop)
          .replace(/ObjHandle\(\d+\)/g,"ObjHandle(?)").replace(/object#\d+/g,"object#?");
        if (!groups.has(key)) groups.set(key,{hashes:new Set(), byPack:runs.map(()=>new Set()), stops:new Set()});
        const group = groups.get(key)!;
        group.hashes.add(hash);
        group.byPack[i].add(jar);
        group.stops.add(stop);
      }
    }
    return {archives:hashes.length, attempted:jars.size, clean:passed, failed:jars.size-passed, skipped:hashes.length-jars.size,
      withInitializerErrors, writes:run.rows.reduce((n,row)=>n+row.writes.length,0)};
  });
  const ranked = [...groups].map(([symptom,g])=>({
    symptom, unique:g.hashes.size, jars:g.byPack.map(ids=>[...ids]), stops:[...g.stops],
  })).sort((a,b)=>b.unique-a.unique || a.symptom.localeCompare(b.symptom));
  assert.equal(byHash.size,failed.size,"Unaccounted failing archive");
  const exactStops = [...exact].map(([event,g])=>({
    event, unique:g.hashes.size, sole:[...g.hashes].filter(h=>byHash.get(h)!.size===1).length,
    jars:g.byPack.map(ids=>[...ids]),
  })).sort((a,b)=>b.unique-a.unique || b.sole-a.sole || a.event.localeCompare(b.event));
  const mixed = [...failed].filter(hash=>clean.has(hash)).length;
  return {packs, distinct:{archives:all.size, attempted:tried.size, failedAnywhere:failed.size,
    cleanWhereAttempted:tried.size-failed.size, bothCleanAndFailed:mixed}, ranked, exactStops};
}

export function compareDemand(previous: Iterable<string>, current: Iterable<string>) {
  const known = new Set<string>(), seen = new Set<string>();
  const totals = () => ({targets:0, seenTargets:0, sites:0, seenSites:0});
  const groups = {game:totals(), neoforge:totals(), java:totals()};
  const unseen: {target:string, jars:number, sites:number}[] = [];
  function consume(lines: Iterable<string>, targets: Set<string>) {
    let header = true;
    for (const line of lines) {
      if (header) {
        assert.equal(line, "jars\tcallers\tsites\tstatus\ttarget\texample");
        header = false;
        continue;
      }
      const [jars,,count,,target] = line.split("\t");
      const sites = Number(count);
      assert(target && Number.isSafeInteger(sites) && Number.isSafeInteger(+jars) && +jars > 0 && sites >= +jars);
      const name = family(target);
      if (!name) continue;
      assert(!targets.has(target), "Duplicate target");
      targets.add(target);
      if (targets === known) continue;
      const group = groups[name];
      group.targets++;
      group.sites += sites;
      if (known.has(target)) {
        group.seenTargets++;
        group.seenSites += sites;
      } else unseen.push({target, jars:+jars, sites});
    }
    assert(targets.size, "No platform targets to compare");
  }
  consume(previous, known);
  consume(current, seen);
  return {groups, unseen:unseen.sort((a,b)=>b.jars-a.jars || b.sites-a.sites || a.target.localeCompare(b.target))};
}
