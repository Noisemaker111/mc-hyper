import {expect,test} from "bun:test";
import {firstBatch, selectLanes, partition, laneReport, workerCounts} from "./constructor-lanes";
import {attempts,missingClasses} from "./constructor-results";

const selected = ["1\tOne","1\tOther","2\tTwo","3\tOk","4\tSide"];
const rows = attempts([
  "1\tOne\ta\t()V\tfailed\tmethod not found: java/io/File.open()V\treg=a",
  "1\tOther\tb\t()V\tfailed\tfield not found: game/Value.CODEC:Ltest/Codec;\t",
  "2\tTwo\tc\t()V\treturned\t\t",
  "3\tOk\td\t()V\treturned\t\treg=d",
  "4\tSide\t\t\tfiltered\t\t",
].join("\n"),selected);
const base = {rows,errors:"1\tOne\tLibrary\tfirst\n2\tTwo\tLibrary\tmissing\n"};

test("staged comparisons select whole archives and reserve controls for the final batch", () => {
  expect(selectLanes(rows,base.errors,["initializers","files"]).map(r=>r.jar)).toEqual([1,1,2]);
  expect(firstBatch(rows,base.errors,["files"])).toBe("1\n");
  expect(() => firstBatch(rows,base.errors,["files","initializers"])).toThrow("no second");
  expect(() => firstBatch(rows,base.errors,["clean"])).toThrow("controls");
  expect(() => selectLanes(rows,base.errors,["files","files"])).toThrow("duplicate");
  expect(() => selectLanes(rows,base.errors,["files","missing"])).toThrow("unknown");
});

test("parallel assignments keep each jar whole and distinguish returned initializers from clean controls", () => {
  const work = partition(rows,base.errors);
  expect([...work.keys()]).toEqual([1,2,3]);
  expect(work.get(1)).toMatchObject({attempts:2,lane:"files",initializers:["Library: first"]});
  expect(work.get(1)!.terminal.length).toBe(2);
  expect(laneReport(base)).toEqual({
    clean:{jars:[3], attempts:1, clean:1, losses:[]},
    files:{jars:[1], attempts:2, clean:0, losses:[]},
    initializers:{jars:[2], attempts:1, clean:0, losses:[]},
  });
  expect(() => partition([...rows,rows[0]],"")).toThrow("duplicate");
  expect(() => partition(rows,"4\tSide\tLibrary\tmissing")).toThrow("without attempted");
});

test("lanes preserve the baseline even after failures move and flag lost registrations", () => {
  const changed = rows.map(r=>({...r,writes:[]}));
  changed[0].error = "field not found: game/Other.CODEC:Ltest/Codec;";
  const report = laneReport(base,{rows:changed,errors:""});
  expect(report.files.losses).toEqual([1]);
  expect(report.clean.losses).toEqual([3]);
  expect(report.initializers.clean).toBe(1);
  expect(() => laneReport(base,{rows:changed.slice(1),errors:""})).toThrow();
});

test("automatic expansion does not shadow existing static field providers", () => {
  const misses = ["game/Bound", "game/Available"].map(n=>({...rows[0],error:"class not found: "+n}));
  const registry = "game/Bound.A:Lgame/Bound;\ngame/Available.of:()Lgame/Bound;";
  expect(missingClasses(misses,name=>({name}),registry)).toEqual(["game/Available"]);
});

test("each jar is assigned once, counting all selected entries but excluding wholly filtered jars from totals", () => {
  const receipt = "1\t3\t2\n2\t1\t1\n3\t1\t1\n4\t0\t1\n";
  expect(workerCounts(rows,receipt)).toEqual({"1":2,"3":1});
  expect(() => workerCounts(rows,receipt+"1\t0\t2")).toThrow("duplicate");
  expect(() => workerCounts(rows,receipt.slice(6))).toThrow("missing worker");
  expect(() => workerCounts(rows,receipt.replace("1\t3\t2","1\t3\t1"))).toThrow("incomplete");
});
