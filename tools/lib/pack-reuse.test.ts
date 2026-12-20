import {expect,test} from "bun:test";
import {compareDemand,crossPackStops,firstPackStops,splitInputs} from "./pack-reuse";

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

test("first stops use each caller's first initializer event and keep its terminal outcome",()=>{
  const inputs = `1\t${a}\ta.jar\n2\t${b}\tb.jar`;
  const row = (jar:number,owner:string,error="")=>({jar,owner,id:owner,descriptor:"()V",
    status:error?"failed":"returned",error,writes:[]});
  const first = {inputs,rows:[row(1,"A","terminal"),row(1,"B","other terminal"),row(2,"C")],
    errors:"1\tA\tDependency\tearliest\n1\tA\tOther\tlater\n2\tC\tDependency\tearliest",focused:false};
  const second = {...first, rows:[row(1,"A"),row(2,"C","terminal")],errors:""};
  const report = firstPackStops([first,second]);
  expect(report.failed).toBe(2);
  expect(report.withInitializer).toBe(2);
  expect(report.ranked[0]).toEqual({event:"initializer Dependency: earliest",unique:2,jars:[[1,2],[]]});
  expect(report.ranked.some(group=>group.event.includes("later"))).toBe(false);
  expect(report.callers.map(row=>[row.pack,row.caller,row.phase,row.terminal])).toEqual([
    [0,"A","initializer","terminal"],[0,"B","terminal","other terminal"],
    [0,"C","initializer",undefined],[1,"C","terminal","terminal"],
  ]);
});

test("the plan retains every archive and counts overlap only after both causes are covered",()=>{
  const c = "c".repeat(64);
  const inputs = "1\t"+a+"\ta.jar\n2\t"+b+"\tb.jar\n3\t"+c+"\tmods\\c.jar";
  const row = (jar:number,owner:string,error:string,status=error?"failed":"returned")=>({
    jar,owner,id:owner,descriptor:"()V",status,error,writes:[],
  });
  const method = "method not found: game/Factory.make(I)V";
  const run = {inputs,rows:[row(1,"A",method),row(2,"B",method),row(3,"C","","filtered")],
    errors:"1\tA\tLibrary\tbroken",focused:false};
  const {plan} = crossPackStops([run,{...run,rows:[row(1,"A",method),row(2,"B",method)],errors:""}],true);
  expect(plan!.groups.map(g=>[g.affected,g.newlyAffected,g.allObservedCovered,g.stillOpen]))
    .toEqual([[2,2,1,1],[1,0,1,0]]);
  expect(plan!.archives[0].map(archive=>[archive.archive,archive.outcome,archive.attempted]))
    .toEqual([["a.jar","failed",1],["b.jar","failed",1],["c.jar","skipped",0]]);
  expect(plan!.archives[0][0].initializers).toEqual([{caller:"A",owner:"Library",error:"broken"}]);
  expect(plan!.archives[1][2].entrypoints).toEqual([]);
});

test("unattributed exception types stay separate work even across matching messages",()=>{
  const error = "java exception: java/lang/IllegalStateException";
  const inputs = "1\t"+a+"\ta.jar\n2\t"+b+"\tb.jar";
  const rows = [1,2].map(jar=>({jar,owner:"A",id:"mod",descriptor:"()V",status:"failed",error,writes:[]}));
  const run = {inputs,rows,errors:"",focused:false};
  const {ranked,plan} = crossPackStops([run,run],true);
  expect(ranked[0].unique).toBe(2);
  expect(plan!.groups.map(row=>[row.affected,row.allObservedCovered,row.stillOpen])).toEqual([[1,1,1],[1,1,0]]);
});

test("rollups group structural failures above per-owner symbols without claiming causation",()=>{
  const c = "c".repeat(64), d = "d".repeat(64), e = "e".repeat(64);
  const inputs = "1\t"+a+"\ta.jar\n2\t"+b+"\tb.jar\n3\t"+c+"\tc.jar\n4\t"+d+"\td.jar\n5\t"+e+"\te.jar";
  const row = (jar:number,owner:string,error:string,status=error?"failed":"returned")=>({
    jar,owner,id:owner,descriptor:"()V",status,error,writes:[],
  });
  const run = {inputs,errors:"",focused:false,rows:[
    row(1,"A","field not found: net/minecraft/Foo.CODEC:Lcom/mojang/serialization/Codec;"),
    row(2,"B","invalid bytecode: invoke_method null receiver for java/util/Map.get(Ljava/lang/Object;)Ljava/lang/Object;"),
    row(3,"C","java exception: java/lang/IllegalStateException"),
    row(4,"D","native bridge error: missing receiver"),
    row(5,"E",""),
  ]};
  // give jar 4 a recorded initializer error (suppressed init) so association is evidence-backed
  const withInit = {...run, errors:"4\tD\tSome/Init\tbad init"};
  const report = crossPackStops([withInit]);
  const byName = new Map(report.rollups.map(r=>[r.name,r]));
  expect(report.distinct.failedAnywhere).toBe(4);
  expect(byName.get("codec/streamcodec API")).toMatchObject({unique:1,of:4,jars:[[1]]});
  expect(byName.get("invalid bytecode")).toMatchObject({unique:1,of:4,jars:[[2]]});
  expect(byName.get("frameless java exception")).toMatchObject({unique:1,of:4,jars:[[3]]});
  expect(byName.get("receiver-shaped execution failure")).toMatchObject({
    unique:2,of:4,jars:[[2,4]],
    alsoRecordedInitializerErrors:{unique:1,jars:[[4]]},
  });
  expect(byName.get("missing symbol/lookup")).toMatchObject({unique:1,of:4,jars:[[1]]});
  // initializer observation mentioning codec counts, but denominator stays distinct failing archives
  const initCodec = crossPackStops([{...run, errors:"5\tE\tSome/CodecOwner\tbad codec init", rows:[
    row(1,"A","method not found: game/Factory.make()V"),
    row(2,"B","invalid bytecode: invoke_method null receiver for java/util/Map.get(Ljava/lang/Object;)Ljava/lang/Object;"),
    row(3,"C","java exception: java/lang/IllegalStateException"),
    row(4,"D","native bridge error: missing receiver"),
    row(5,"E","java exception: java/lang/RuntimeException"),
  ]}]);
  const codec = initCodec.rollups.find(r=>r.name==="codec/streamcodec API");
  expect(codec).toMatchObject({unique:1,of:5,jars:[[5]]});
  expect(initCodec.packs[0].skipped).toBe(0);
});
