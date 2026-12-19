import {expect,test} from "bun:test";
import {windows} from "../inspect-code";

test("source windows deduplicate context and bound embedded data",()=>{
  const lines=["one","two","three","four","x".repeat(33893)];
  expect(windows(lines,":2-3",0)).toEqual(["2 two","3 three"]);
  expect(windows(lines,"::t",1)).toEqual(["1 one","2 two","3 three","4 four"]);
  expect(windows(lines,":5",0)[0].length).toBeLessThan(260);
  expect(windows(Array(100).fill("hi"),":1-100",0).at(-1)).toContain("limited");
  expect(()=>windows(lines,"::missing",0)).toThrow("No matches");
  expect(()=>windows(lines,":0-2",0)).toThrow("Range outside");
});
