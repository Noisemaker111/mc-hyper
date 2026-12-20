import {expect,test} from "bun:test";
import {compareDemand,crossPackStops,splitInputs} from "./pack-reuse";

const a = "a".repeat(64), b = "b".repeat(64);
test("same archive across packs and entrypoints counts once without hiding mixed outcomes",()=>{
  const inputs = "1\t"+a+"\ta.jar\n2\t"+b+"\tb.jar";
  const row = (jar:number,owner:string,error="")=>({jar,owner,id:owner,descriptor:"()V",
    status:error?"failed":"returned",error,writes:[]});
  const stop = "method not found: game/Example.run()V";
  const first = {inputs,rows:[row(1,"A",stop),row(1,"B",stop),row(2,"C")],errors:"",focused:false};
  const second = {...first, rows:[row(1,"A",stop),row(2,"C",stop)]};
  const result = crossPackStops([first,second]);
  expect(result.distinct).toEqual({archives:2,attempted:2,failedAnywhere:2,cleanWhereAttempted:0,bothCleanAndFailed:1});
  expect(result.ranked[0].unique).toBe(2);
  expect(result.ranked[0].jars).toEqual([[1],[1,2]]);
  expect(crossPackStops([{...first,errors:"2\tC\tLibrary\tbad init"}]).packs[0].clean).toBe(0);
  const overlap = crossPackStops([{...first,errors:"1\tA\tLibrary\tbad init\n1\tB\tLibrary\tbad init"}]);
  expect(overlap.ranked).toHaveLength(2);
  expect(overlap.packs[0].withInitializerErrors).toBe(1);
  expect(overlap.distinct.failedAnywhere).toBe(1);
  expect(()=>crossPackStops([{...first,focused:true}])).toThrow();
});
test("identical bytes across renamed archives are excluded, replaced archives stay in",()=>{
  expect(splitInputs("1\t"+a+"\tx.jar", "1\t"+b+"\tx.jar\n2\t"+a+"\ty.jar\n"))
    .toEqual({base:1,next:2,identical:1,novel:[[b,"x.jar"]]});
  expect(()=>splitInputs("1\t"+a+"\tx", "1\t"+b+"\ty\n2\t"+b+"\tz")).toThrow();
});
test("count exact members and sites separately, regardless of registration",()=>{
  const header = "jars\tcallers\tsites\tstatus\ttarget\texample";
  const row = (key:string,n=1)=>"1\t1\t"+n+"\texternal\t"+key+"\tCaller";
  const same = row("net/minecraft/A.foo:(I)V",7);
  const base = [header,same,row("java/util/List.size:()I")];
  const {groups,unseen} = compareDemand(base,[header,same,row("net/minecraft/A.foo:(J)V"),
    row("net/neoforged/B.key:I",4),row("other/Mod.a:I")]);
  expect(groups.game).toEqual({targets:2,seenTargets:1,sites:8,seenSites:7});
  expect(groups.neoforge.seenSites).toBe(0);
  expect(unseen.map(x=>x.target)).toEqual(["net/neoforged/B.key:I","net/minecraft/A.foo:(J)V"]);
  expect(()=>compareDemand(base,[header,same,same])).toThrow();
  expect(()=>compareDemand(base,[header])).toThrow();
});

test("exact stops separate overloads and initializer failures across all copies",()=>{
  const inputs = "1\t"+a+"\ta.jar\n2\t"+b+"\tb.jar";
  const call = "method not found: game/Factory.make(I)V";
  const other = "method not found: game/Factory.make(J)V";
  const row = (jar:number,owner:string,error:string)=>({jar,owner,id:owner,descriptor:"()V",
    status:"failed",error,writes:[]});
  const one = {inputs,rows:[row(1,"A",call),row(1,"B",call),row(2,"C",call)],errors:"",focused:false};
  const two = {...one,rows:[row(1,"A",other),row(2,"C",call)],errors:"1\tA\tDependency\t"+call};
  const {exactStops} = crossPackStops([one,two]);
  expect(exactStops).toHaveLength(3);
  expect(exactStops[0]).toEqual({event:call,unique:2,sole:1,jars:[[1,2],[2]]});
  expect(exactStops.find(e=>e.event===other)?.sole).toBe(0);
  expect(exactStops.find(e=>e.event==="initializer: Dependency: "+call)?.jars).toEqual([[],[1]]);
});
