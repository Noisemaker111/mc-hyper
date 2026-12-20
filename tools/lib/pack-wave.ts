import assert from "node:assert/strict";
import {losses,sameInputs,type loadRun} from "./constructor-loop";
import {compare} from "./constructor-results";
import {partition} from "./constructor-lanes";
import {crossPackStops} from "./pack-reuse";

type Run = Awaited<ReturnType<typeof loadRun>>;
type Sample = Pick<Run,"inputs"|"rows"|"errors"|"focused">;

// Compare every occurrence of a jar in its own environment. A hash is
// recovered only when none of its attempted entrypoints in any pack failed.
export function transitions(pairs: {before:Sample,after:Sample}[]) {
  assert(pairs.length, "No pack observations");
  const outcomes = new Map<string,{before:boolean,after:boolean,changed:boolean}>();
  for (const {before,after} of pairs) {
    assert(!before.focused && !after.focused,"Incomplete population");
    assert.equal(before.inputs,after.inputs,"Different inputs");
    const hashes = before.inputs.trimEnd().split(/\r?\n/).map(row=>row.split("\t")[1]);
    const a = partition(before.rows,before.errors), b = partition(after.rows,after.errors);
    assert.equal(a.size,b.size,"Changed attempted jars");
    for (const [id,old] of a) {
      const current = b.get(id), hash = hashes[id-1];
      assert(hash && current && old.attempts===current.attempts,"Changed attempted entries");
      const row = outcomes.get(hash) ?? {before:false,after:false,changed:false};
      row.before ||= old.lane!=="clean";
      row.after ||= current.lane!=="clean";
      // Ignore only the transient object handle, never the field slot.
      const normalize = (s:string[]) => JSON.stringify(s)
        .replace(/FieldOutOfBounds\(\d+, /g,"FieldOutOfBounds(?, ")
        .replace(/ObjHandle\(\d+\)/g,"ObjHandle(?)").replace(/object#\d+/g,"object#?");
      row.changed ||= normalize(old.terminal)!==normalize(current.terminal)
        || normalize(old.initializers)!==normalize(current.initializers);
      outcomes.set(hash,row);
    }
  }
  const result = {recovered:[] as string[],regressed:[] as string[],changedFailure:[] as string[],unchangedFailure:[] as string[],keptClean:[] as string[]};
  for (const [hash,r] of outcomes) {
    const key = !r.before ? (r.after?"regressed":"keptClean")
      : !r.after ? "recovered" : r.changed ? "changedFailure" : "unchangedFailure";
    result[key].push(hash);
  }
  return result;
}

export function compareWave(pairs:{before:Run, after:Run}[], providerExperiment=false) {
  const baselineBinaries = new Set(pairs.map(({before}) => before.probeBinary));
  const candidateBinaries = new Set(pairs.map(({after}) => after.probeBinary));
  assert(baselineBinaries.size <= 1, "The baseline packs have different constructor executable receipts");
  assert(candidateBinaries.size <= 1, "The candidate packs have different constructor executable receipts");
  const baselineProbeBinary = baselineBinaries.values().next().value;
  const probeBinary = candidateBinaries.values().next().value;
  const controls = pairs.map(({before,after})=>{
    sameInputs(before,after);
    const added = after.mode.support.filter(s=>!before.mode.support.includes(s));
    if (providerExperiment && added.length) {
      assert.equal(before.mode.interpreter,after.mode.interpreter,"Changed execution mode");
      assert.equal(before.mode.execution,after.mode.execution,"Changed execution scope");
      assert.equal(before.mode.enumDigest,after.mode.enumDigest,"Changed transformed enum");
      assert(before.mode.support.every(owner=>after.mode.support.includes(owner)),"Removed support");
      assert.deepEqual(after.mode.support,[...before.mode.support,...added],"Reordered support");
      assert.equal(new Set(added).size,added.length,"Duplicate provider");
      if (before.mode.patch) {
        assert.equal(before.mode.patch.digest,after.mode.patch?.digest,"Changed patch build");
        assert(before.mode.patch.owners.every(owner=>after.mode.patch?.owners.includes(owner)),"Removed patch");
      } else if (after.mode.patch) assert(after.mode.patch.serverEvidence,"Missing server patch proof");
    } else assert.deepEqual(before.mode,after.mode,"Changed executable providers or execution mode");
    assert.deepEqual(before.rows.map(r=>[r.jar,r.owner]), after.rows.map(r=>[r.jar,r.owner]),"Entrypoints changed");
    const {changed} = compare(before.rows,after.rows,{before:before.errors,after:after.errors});
    const initializerChanges = changed.filter(c=>c.newInit);
    return {base:before.dir,current:after.dir,...losses(before,after),
      added,
      newInitializerCallers:initializerChanges.filter(c=>!c.oldInit?.length && c.newInit?.length).length,
      initializerChanges};
  });
  if (providerExperiment) assert(controls.some(c=>c.added.length),"Expected added providers in at least one pack");
  const previous = crossPackStops(pairs.map(p=>p.before));
  const current = crossPackStops(pairs.map(p=>p.after));
  const changes = transitions(pairs);
  assert.equal(previous.distinct.failedAnywhere-changes.recovered.length+changes.regressed.length,
    current.distinct.failedAnywhere, "Failure accounting mismatch");
  const noLoss = !changes.regressed.length && controls.every(c=>!c.returns && !c.clean && !c.missing);
  return {providerExperiment,baselineProbeBinary,probeBinary,controls,noLoss,allClean:current.distinct.failedAnywhere===0,changes,previous,current};
}
