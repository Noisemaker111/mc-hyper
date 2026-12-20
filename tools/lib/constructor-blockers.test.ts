import {expect,test} from "bun:test";
import {numericProviders,fieldProviders,blockerReport,gameDeclaration,patchedEnumCandidates} from "./constructor-blockers";
import {attempts} from "./constructor-results";

const owner = "net/minecraft/Example";
const api = "method not found: "+owner+".make(I)V";
test("only patch-added public enum bodies qualify, including failures hidden by a return",()=>{
  const rows=attempts("1\tA\tm\t()V\treturned\t\t\n2\tB\tn\t()V\tfailed\t"+api+"\t",["1\tA","2\tB"]);
  const run={rows,errors:"1\tA\tLibrary\t"+api+"\n1\tA\tOther\t"+api};
  const type=(access=1,desc="(I)V")=>()=>({name:owner,access:0x4000,superName:"java/lang/Enum",methods:[{name:"make",desc,access}]});
  const base=type(1,"(J)V");
  const candidate=patchedEnumCandidates(run,base,type(),new Set());
  expect(candidate).toHaveLength(1);
  expect(candidate[0].jars.sort()).toEqual([1,2]);
  for (const other of [base,type(9),type(0x401),type(0x101),()=>undefined,()=>({...type()(),access:0})])
    expect(patchedEnumCandidates(run,base,other,new Set())).toEqual([]);
  expect(patchedEnumCandidates(run,type(),type(),new Set())).toEqual([]);
  expect(patchedEnumCandidates(run,base,type(),new Set([owner]))).toEqual([]);
});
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

test("enable a verified game field only for its observed static contract",()=>{
  const contract={owner,name:"VALUE",desc:"I"};
  const rows = attempts("1\tA\tm\t()V\treturned\t\t",["1\tA"]);
  const errors = "1\tA\tLibrary\tfield not found: "+owner+".VALUE:I";
  const declaration=(access=9)=>()=>({name:owner,fields:[{...contract,access}],methods:[]});
  expect(fieldProviders({rows,errors},declaration(),[contract])).toEqual([owner]);
  expect(fieldProviders({rows,errors},declaration(1),[contract])).toEqual([]);
  expect(fieldProviders({rows,errors},declaration(),[])).toEqual([]);
  expect(fieldProviders({rows,errors:errors+"I"},declaration(),[contract])).toEqual([]);
});

test("numeric experiments require a public static body without callbacks or initialization",()=>{
  const rows=attempts("1\tA\tm\t()V\tfailed\tmethod not found: "+owner+".f(IF)F\t",["1\tA"]);
  const run={rows,errors:""};
  const valid=[0x1a,0x86,0x23,0x6a,0x0d,0x6a,0xae];
  const cls=(bytes=valid,access=9,name="f")=>({name:owner,superName:"java/lang/Object",interfaces:[],
    methods:[{name,desc:"(IF)F",access,code:{bytes:Uint8Array.from(bytes),handlers:[]}}]});
  expect(numericProviders(run,()=>cls(),()=>false)).toEqual([owner]);
  expect(numericProviders(run,()=>cls(),()=>true)).toEqual([]);
  for (const c of [cls([0xb8,0xae]),cls([0x10,0x1a,0xae]),cls([0x23,0xac]),cls(valid,1),cls(valid,0x29),
    {...cls(),methods:[...cls().methods,...cls(valid,8,"<clinit>").methods]}])
    expect(numericProviders(run,()=>c,()=>false)).toEqual([]);
});
