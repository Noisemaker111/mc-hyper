// Keep a jar with multiple entrypoints on one queue. A terminal failure
// outranks initializer-only symptoms. Other failures remain in the receipt.
import assert from "node:assert/strict";
import {compare, type Attempt} from "./constructor-results";

function group(error: string) {
  // Ignore parameter and return types when assigning an unresolved member.
  error = error.replace(/^((?:field|method) not found: [^:(]+).*/, "$1");
  if (/java\/(?:io|nio\/file)\/|FileSystem|directory provider|FML path/.test(error)) return "files";
  if (/\$Properties\.|\/BlockBehaviour\$|\/Item\$Properties/.test(error)) return "properties";
  if (/Codec|CODEC|DataResult|Registr(?:y|ies)|DeferredHolder|DeferredRegister/.test(error)) return "registries";
  if (/^(field|class|method) not found: net\/minecraft\//.test(error)) return "game";
  if (/java exception:/.test(error)) return "exceptions";
  if (/invalid bytecode|native bridge error|java\/|jdk\/|sun\//.test(error)) return "runtime";
  return "providers";
}

export type JarWork = {jar:number, lane:string, attempts:number, terminal:string[], initializers:string[]};
export function partition(rows: Attempt[], errors: string) {
  const jars = new Map<number, JarWork>();
  const attempted = new Set<string>();
  for (const row of rows) {
    if (!["failed","returned"].includes(row.status)) continue;
    const key = row.jar + "\t" + row.owner;
    assert(!attempted.has(key), "duplicate attempt");
    attempted.add(key);
    if (!jars.has(row.jar)) jars.set(row.jar, {jar:row.jar,lane:"clean",attempts:0,terminal:[],initializers:[]});
    const work = jars.get(row.jar)!;
    work.attempts++;
    if (row.status === "failed") work.terminal.push(row.error);
  }
  for (const event of errors.split(/\r?\n/).filter(Boolean)) {
    const [jar, owner, source, message] = event.split("\t");
    assert(source && message && attempted.has(jar + "\t" + owner), "initializer without attempted caller");
    jars.get(Number(jar))!.initializers.push(source + ": " + message);
  }
  for (const work of jars.values()) {
    if (work.terminal.length) work.lane = group(work.terminal[0]);
    else if (work.initializers.length) work.lane = "initializers";
  }
  assert(jars.size, "no attempted jars");
  return jars;
}

export function laneReport(base: {rows:Attempt[],errors:string}, current = base) {
  const before = partition(base.rows,base.errors);
  const after = partition(current.rows,current.errors);
  const diff = compare(base.rows,current.rows,{before:base.errors,after:current.errors});
  const flagged = new Set(diff.changed.filter(c => c.removedWrites?.length ||
    c.cleanBefore && !c.cleanAfter || c.before === "returned" && c.after !== "returned").map(c=>c.jar));
  const lanes = new Map<string,{jars:number[],attempts:number,clean:number,losses:number[]}>();
  for (const work of before.values()) {
    const {jar,lane,attempts} = work;
    const now = after.get(jar);
    assert(now && attempts === now.attempts, "changed attempts for jar " + jar);
    if (!lanes.has(lane)) lanes.set(lane,{jars:[],attempts:0,clean:0,losses:[]});
    const result = lanes.get(lane)!;
    result.jars.push(jar);
    result.attempts += attempts;
    if (now.lane === "clean") result.clean++;
    if (flagged.has(jar)) result.losses.push(jar);
  }
  assert(before.size === after.size,"changed attempted population");
  return Object.fromEntries([...lanes].sort(([a],[b])=>a.localeCompare(b)));
}

export function workerCounts(rows: Attempt[], assignments: string) {
  const pending = new Map<number,number>(), attempted = new Set<number>();
  for (const row of rows) {
    pending.set(row.jar, (pending.get(row.jar) ?? 0) + 1);
    if (row.status === "returned" || row.status === "failed") attempted.add(row.jar);
  }
  const workers = new Map<number,number>();
  for (const line of assignments.split(/\r?\n/).filter(Boolean)) {
    assert(/^\d+\t\d+\t\d+$/.test(line),"invalid worker assignment");
    const [jar,worker,count] = line.split("\t").map(Number);
    assert(pending.get(jar) === count, "duplicate, unknown or incomplete jar assignment " + jar);
    pending.delete(jar);
    if (attempted.has(jar)) workers.set(worker, (workers.get(worker) ?? 0) + 1);
  }
  assert(!pending.size, "missing worker assignments");
  return Object.fromEntries(workers);
}

// Keep the original jar partition even after a failure moves to another
// subsystem. Filtered companions travel with the rest of their archive.
export function selectLanes(rows: Attempt[], errors: string, requested: string[]) {
  const work = partition(rows,errors);
  const names = new Set([...work.values()].map(w=>w.lane));
  assert(requested.length && new Set(requested).size === requested.length,"empty or duplicate lane");
  for (const name of requested) assert(names.has(name),"unknown or empty baseline lane " + name);
  return rows.filter(row => requested.includes(work.get(row.jar)?.lane ?? ""));
}

// For a complete run, drain the first group before scheduling the rest.
// Include untouched clean controls and filtered-only jars in the last batch.
export function firstBatch(rows: Attempt[], errors: string, requested: string[]) {
  assert(!requested.includes("clean"),"clean controls run with the final batch");
  const jars = new Set(selectLanes(rows,errors,requested).map(row=>row.jar));
  assert([...partition(rows,errors).values()].some(w=>w.lane!=="clean" && !jars.has(w.jar)),
    "no second group of failing jars");
  return [...jars].sort((a,b)=>a-b).join("\n")+"\n";
}
