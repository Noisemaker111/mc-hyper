import {expect,test} from "bun:test";
import {transitions,compareWave} from "./pack-wave";
import type {loadRun} from "./constructor-loop";

const hash = "a".repeat(64);
function sample(error="",writes=["block=example:a"],errors="") {
  const rows = [{jar:1,owner:"Example",id:"example",descriptor:"()V",
    status:error?"failed":"returned",error,writes}];
  return {dir:"example",rows,errors,inputs:"1\t"+hash+"\ta.jar",libraries:"",declarations:"",
    mode:{execution:"enums",interpreter:false,support:[]},focused:false} as Awaited<ReturnType<typeof loadRun>>;
}

test("shared bytes require a clean outcome everywhere, including initializer errors",()=>{
  const failed = sample("missing"),clean = sample(),hidden = sample("",[],"1\tExample\tLib\tfailure");
  const pairs = [{before:failed,after:clean},{before:failed,after:hidden}];
  const partial = compareWave(pairs);
  expect(partial.changes.changedFailure).toEqual([hash]);
  expect(partial.changes.recovered).toEqual([]);
  expect(partial.noLoss).toBe(false);
  expect(partial.allClean).toBe(false);
  expect(transitions(pairs.map(p=>({...p,after:clean}))).recovered).toEqual([hash]);
});
test("loss in one pack stays visible even when another recovers the same jar",()=>{
  const failed = sample("missing"),clean = sample();
  const report = compareWave([{before:failed,after:clean},{before:clean,after:failed}]);
  expect(report.changes.recovered).toHaveLength(0);
  expect(report.noLoss).toBe(false);
  expect(report.controls[1].returns).toBe(1);
  const missing = compareWave([{before:clean,after:sample("",["block=example:b"])}]);
  expect(missing.allClean).toBe(true);
  expect(missing.noLoss).toBe(false);
  expect(missing.controls[0].missing).toBe(1);
});
test("focus, changed provider, changed constructor and altered inputs cannot establish a comparison",()=>{
  const before=sample();
  for (const edit of [{focused:true},{inputs:"other"},{mode:{...before.mode,interpreter:true}},
    {rows:[{...before.rows[0],descriptor:"(I)V"}]}]) {
    expect(()=>compareWave([{before,after:{...before,...edit}}])).toThrow();
  }
  expect(()=>transitions([])).toThrow();
});

test("candidate packs must use the same probe binary",()=>{
  const before=sample();
  const after={...sample(),probeBinary:"b".repeat(64)};
  expect(compareWave([{before,after},{before,after}]).probeBinary).toBe(after.probeBinary);
  expect(()=>compareWave([{before,after},{before,after:{...after,probeBinary:"c".repeat(64)}}])).toThrow();
  expect(()=>compareWave([{before,after},{before,after:sample()}])).toThrow();
  expect(()=>compareWave([{before,after},{before:after,after}])).toThrow();
  const pinnedBaseline={...before,probeBinary:"a".repeat(64)};
  expect(compareWave([{before:pinnedBaseline,after}]).baselineProbeBinary).toBe(pinnedBaseline.probeBinary);
  expect(compareWave([{before,after:sample()}]).probeBinary).toBeUndefined();
});

test("provider experiments keep controls and duplicate writes visible",()=>{
  const before=sample("missing",["block=x:a","block=x:a"]);
  const after=sample("next",["block=x:a"],"1\tExample\tLibrary\tinit failed");
  after.mode.support.push("Provider");
  expect(()=>compareWave([{before,after}])).toThrow();
  const result=compareWave([{before,after}],true);
  expect(result.noLoss).toBe(false);
  expect(result.controls[0].missing).toBe(1);
  expect(result.controls[0].newInitializerCallers).toBe(1);
  after.mode.interpreter=true;
  expect(()=>compareWave([{before,after}],true)).toThrow();
});

test("provider trials retain unchanged controls while rejecting empty or reordered trials",()=>{
  const before=sample("missing"), after=sample();
  before.mode.support.push("Base");
  after.mode.support.push("Base","New");
  const control={before:sample(),after:sample()};
  const trial={before,after};
  expect(compareWave([control,trial],true).controls.map(c=>c.added)).toEqual([[],["New"]]);
  expect(()=>compareWave([control],true)).toThrow();
  after.mode.support.reverse();
  expect(()=>compareWave([trial],true)).toThrow();
  after.mode.support=["Base","New","New"];
  expect(()=>compareWave([trial],true)).toThrow();
  after.mode.support=["Base","New"];
  control.after.mode.interpreter=true;
  expect(()=>compareWave([control,trial],true)).toThrow();
});
