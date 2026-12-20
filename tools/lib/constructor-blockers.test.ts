import {expect,test} from "bun:test";
import {blockerReport,gameDeclaration} from "./constructor-blockers";
import {attempts} from "./constructor-results";

const owner = "net/minecraft/Example";
const api = "method not found: "+owner+".make(I)V";
const named = (name:string) => name===owner ?
  {name,fields:[],methods:[{name:"make",desc:"(I)V",access:8}]} : undefined;

test("check exact kind and descriptor, including replacement classes",()=>{
  expect(gameDeclaration(api,named)).toMatchObject({kind:"static method",source:"named"});
  expect(gameDeclaration(api.replace("(I)","(J)"),named)).toBeUndefined();
  expect(gameDeclaration(api.replace("method","field"),named)).toBeUndefined();
  expect(gameDeclaration(api,named,name=>({name,fields:[],methods:[]}))).toBeUndefined();
  expect(gameDeclaration("class not found: java/lang/Example",named)).toBeUndefined();
});

test("report jar changes once, deduplicate dependencies and retain lost controls",()=>{
  const keys=["1\tA","1\tB","2\tC","3\tD","4\tE"];
  const make=(errs:string[])=>({errors:"",rows:attempts(errs.map((err,i)=>
    keys[i]+"\tmod\t()V\t"+(err?"failed":"returned")+"\t"+err+"\t").join("\n"),keys)});
  const before=make([api,api,"object#1","other",""]);
  const after=make([api,"other","object#72","",api]);
  const report=blockerReport(before,after,named);
  expect(report.totals).toMatchObject({originalFailures:3,clean:1,changedStop:1,sameStop:1,
    matchedJars:1,lostCleanCalls:1,lostReturns:1});
  expect(blockerReport(before,before,named).dependencies[0].jars).toEqual([1]);
  expect(blockerReport(before,before,named).details[0].failures.length).toBe(2);
  expect(()=>blockerReport(before,{...after,rows:after.rows.slice(1)},named)).toThrow();
});
