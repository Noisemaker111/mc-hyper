import assert from "node:assert/strict";
import {partition} from "./constructor-lanes";
import {family as errorFamily, initializerEvents, type Attempt} from "./constructor-results";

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
type RankedStop = {symptom:string, hashes:Set<string>};

export function firstPackStops(runs:Evidence[]) {
  const groups = new Map<string,{hashes:Set<string>, byPack:Set<number>[]}>();
  const failed = new Set<string>(), withInitializer = new Set<string>();
  const callers = runs.flatMap((run, pack)=>{
    assert(!run.focused, "Use unfiltered runs");
    const first = new Map<Attempt,{owner:string,error:string}>();
    for (const {row,owner,error} of initializerEvents(run.errors,run.rows)) {
      if (!first.has(row)) first.set(row,{owner,error});
    }
    const inputs = [...archives(run.inputs)];
    return run.rows.flatMap(row=>{
      const initializer = first.get(row);
      if (!initializer && !row.error) return [];
      const [hash,path] = inputs[row.jar-1];
      failed.add(hash);
      if (initializer) withInitializer.add(hash);
      const error = initializer?.error ?? row.error;
      const phase = initializer ? "initializer" : "terminal";
      // Keep exception categories visible, but callers without a frame do not
      // provide evidence of one shared failure site.
      const independent = /^java exception:/.test(error);
      const event = initializer ? `${phase} ${initializer.owner}: ${error}` : `${phase}: ${error}`;
      const key = independent ? `${event}\0${hash}` : event;
      if (!groups.has(key)) groups.set(key,{hashes:new Set(),byPack:runs.map(()=>new Set())});
      const group = groups.get(key)!;
      group.hashes.add(hash);
      group.byPack[pack].add(row.jar);
      return [{pack,hash,archive:path.split(/[\\/]/).at(-1),caller:row.owner,phase,initializer,
        terminal:row.error || undefined}];
    });
  });
  const ranked = [...groups].map(([event,g])=>({event:event.split("\0")[0],unique:g.hashes.size,
    jars:g.byPack.map(ids=>[...ids])})).sort((a,b)=>b.unique-a.unique || a.event.localeCompare(b.event));
  return {failed:failed.size,withInitializer:withInitializer.size,ranked,callers};
}

function recordCoverage(groups:Map<string,RankedStop>, key:string, symptom:string, hash:string) {
  if (!groups.has(key)) groups.set(key,{symptom,hashes:new Set()});
  groups.get(key)!.hashes.add(hash);
}

// Rank by archives whose entire set of currently observed failures is covered.
// An archive may reach a new failure once its current observations are resolved.
function rankWork(groups:RankedStop[]) {
  const remaining = new Map<string,number>();
  for (const group of groups)
    for (const hash of group.hashes) remaining.set(hash, (remaining.get(hash) ?? 0) + 1);
  const seen = new Set<string>();
  let open = remaining.size;
  const work: {symptom:string, affected:number, newlyAffected:number, allObservedCovered:number, stillOpen:number}[] = [];
  while (groups.length) {
    const [best] = groups.map((group,index)=>({
      ...group, index,
      newlyAffected:[...group.hashes].filter(hash=>!seen.has(hash)).length,
      allObservedCovered:[...group.hashes].filter(hash=>remaining.get(hash)===1).length,
    })).sort((a,b)=>b.allObservedCovered-a.allObservedCovered || b.newlyAffected-a.newlyAffected ||
      b.hashes.size-a.hashes.size || a.symptom.localeCompare(b.symptom));
    groups.splice(best.index,1);
    for (const hash of best.hashes) {
      seen.add(hash);
      remaining.set(hash,remaining.get(hash)!-1);
    }
    open-=best.allObservedCovered;
    work.push({symptom:best.symptom,affected:best.hashes.size,newlyAffected:best.newlyAffected,
      allObservedCovered:best.allObservedCovered,stillOpen:open});
  }
  return work;
}

function archiveDetails(run:Evidence) {
  const rowsByJar = Map.groupBy(run.rows,row=>row.jar);
  const initializersByJar = Map.groupBy(initializerEvents(run.errors,run.rows),event=>event.row.jar);
  return [...archives(run.inputs)].map(([hash,path],index)=>{
    const jar = index+1;
    const rows = rowsByJar.get(jar) ?? [];
    const initializers = (initializersByJar.get(jar) ?? []).map(({row,owner,error})=>({caller:row.owner,owner,error}));
    const attempted = rows.filter(row=>row.status==="failed" || row.status==="returned").length;
    const outcome = !attempted ? "skipped" : rows.some(row=>row.status==="failed") || initializers.length ? "failed" : "clean";
    return {jar,archive:path.split(/[\\/]/).at(-1),hash,outcome,attempted,entrypoints:rows,initializers};
  });
}

type Rollup = {name:string, predicate:string, unique:number, of:number, jars:number[][],
  alsoRecordedInitializerErrors:{unique:number, jars:number[][]}};

function rollupsFor(runs:Evidence[], failed:Set<string>): Rollup[] {
  const defs: {name:string, predicate:string, match:(stop:string, prefix:string)=>boolean}[] = [
    {name:"codec/streamcodec API",
      predicate:'observation text contains "codec" (case-insensitive; terminal or initializer)',
      match:(stop)=>/codec/i.test(stop)},
    {name:"invalid bytecode",
      predicate:"terminal observation starts with \"invalid bytecode:\"",
      match:(stop,prefix)=>!prefix && stop.startsWith("invalid bytecode:")},
    {name:"frameless java exception",
      predicate:"terminal observation starts with \"java exception:\" (recorded format has no Java stack frame)",
      match:(stop,prefix)=>!prefix && stop.startsWith("java exception:")},
    {name:"receiver-shaped execution failure",
      predicate:"terminal missing/null/without-receiver execution failure",
      match:(stop,prefix)=>!prefix && /missing receiver|invoke_method null receiver|invokevirtual without receiver/.test(stop)},
    {name:"missing symbol/lookup",
      predicate:"field/method/class not found (terminal or initializer)",
      match:(stop)=>/^(field|method|class) not found:/.test(stop)},
  ];
  const of = failed.size;
  const buckets = defs.map(()=>({hashes:new Set<string>(), byPack:runs.map(()=>new Set<number>()),
    initHashes:new Set<string>(), initByPack:runs.map(()=>new Set<number>())}));
  runs.forEach((run, i)=>{
    const hashes = [...archives(run.inputs).keys()];
    const jars = partition(run.rows,run.errors);
    for (const [jar, work] of jars) {
      const hash = hashes[jar-1];
      assert(hash, "Unknown jar in observation");
      if (work.lane === "clean") continue;
      const hasInit = work.initializers.length > 0;
      const observations = [...work.terminal.map(stop=>({stop,prefix:""})),
        ...work.initializers.map(stop=>({stop,prefix:"initializer: "}))];
      defs.forEach((def, di)=>{
        if (!observations.some(({stop,prefix})=>def.match(stop,prefix))) return;
        const b = buckets[di];
        b.hashes.add(hash);
        b.byPack[i].add(jar);
        if (hasInit) { b.initHashes.add(hash); b.initByPack[i].add(jar); }
      });
    }
  });
  return defs.map((def, di)=>{
    const b = buckets[di];
    return {name:def.name, predicate:def.predicate, unique:b.hashes.size, of,
      jars:b.byPack.map(ids=>[...ids]),
      alsoRecordedInitializerErrors:{unique:b.initHashes.size, jars:b.initByPack.map(ids=>[...ids])}};
  }).filter(r=>r.unique>0);
}

// One archive may fail at several entrypoints or be clean in one environment
// and fail in another. Retain all observations but count its bytes just once.
export function crossPackStops(runs:Evidence[], plan=false) {
  const all = new Set<string>(), tried = new Set<string>(), failed = new Set<string>(), clean = new Set<string>();
  // Preserve descriptors and phase. A single archive may expose several
  // errors, or the same error in more than one environment.
  const byHash = new Map<string,Set<string>>();
  const exact = new Map<string,{hashes:Set<string>,byPack:Set<number>[]}>();
  const groups = new Map<string, {hashes:Set<string>, byPack:Set<number>[], stops:Set<string>}>();
  const workGroups = new Map<string,RankedStop>();
  const packs = runs.map((run, i)=>{
    assert(!run.focused, "Use unfiltered runs");
    const inputs = archives(run.inputs);
    const hashes = [...inputs.keys()];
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
        if (plan) {
          // Exception types without a throwing frame don't identify a shared cause.
          const independent = /^java exception:/.test(stop);
          const name = inputs.get(hash)!.split(/[\\/]/).at(-1);
          recordCoverage(workGroups,independent?key+"\0"+hash:key,independent?`${key} (${name})`:key,hash);
        }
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
    cleanWhereAttempted:tried.size-failed.size, bothCleanAndFailed:mixed}, ranked, exactStops,
    rollups: rollupsFor(runs, failed),
    ...(plan && {plan:{
      groups:rankWork([...workGroups.values()]),
      archives:runs.map(archiveDetails),
    }}),
  };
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
