import {expect,test} from "bun:test";
import {mkdirSync,mkdtempSync,renameSync,rmSync,writeFileSync} from "node:fs";
import {tmpdir} from "node:os";
import {join} from "node:path";
import {Changes, confirm, inspectLog, outcome, plan, runtimeContracts, sourceFiles, watchEdits, watcherCommand} from "./edit-check";
import {ROOT, which} from "./machine";

const pass={code:0,output:"test result: ok. 65 passed; 0 failed; 12 ignored;"};
const fail={code:101,output:"test path::read ... FAILED\nthread 'path::read' panicked at src/path.rs:12:1:"};
const noBuild={code:101,output:"error[E0308]: mismatched types"};
const src="crates/mchyper-jvmrt/src/mod_shims.rs";

test("an edited test uses an exact path even when several files share its suffix",()=>{
  const jobs=plan(ROOT,["lib/run.test.ts","tools/lib/run.test.ts"]);
  expect(jobs).toEqual([["bun","run","test:fast"],["bun","test","./tools/lib/run.test.ts"]]);
});

test("isolated tool edits avoid unrelated Git and server tests without shrinking the fallback",()=>{
  const jobs=plan(ROOT,["tools/pack-blockers.ts","tools/lib/constructor-loop.test.ts"]);
  expect(jobs).toEqual([[process.execPath,"test","./tools/lib/lint.test.ts","./tools/lib/constructor-loop.test.ts",
    "./tools/lib/constructor-results.test.ts"]]);
  expect(plan(ROOT,["tools/pack-blockers.ts","lib/run.ts"])[0]).toEqual(["bun","run","test:fast"]);
});

test("actual runtime literal bindings, class aliases, malformed arrays and overloads",()=>{
  const check=(desc:string, id=8)=>runtimeContracts(new Map([["test.rs",[
    "pub const CLASS_ONE: ClassId = ClassId(7);",
    "pub const SHIM_CLASS_TWO: ClassId = ClassId("+id+");",
    'reg(loader, state, count, "pkg/Type", "a", "(I)V",',
    'reg_ctx(loader, &state, &mut count, "pkg/Type", "a", "'+desc+'",',
  ].join("\n")]]));
  expect(check("([Ljava/lang/String;I)[F").errors).toEqual([]);
  expect(check("(I)V").warnings).toHaveLength(1);
  expect(check("(J)V").warnings).toHaveLength(0);
  expect(check("([V)V").errors).toHaveLength(1);
  expect(check("(Lpkg/Foo)V").errors).toHaveLength(1);
  expect(check("()V",7).errors[0]).toContain("reuses class ID");
});

test("zero work, compiler errors and test failures have different outcomes",async()=>{
  expect(outcome({code:0,output:"0 pass\n0 fail"}).phase).toBe("blocked");
  expect(outcome({code:0,output:"compilation finished"}).phase).toBe("blocked");
  expect(await confirm(async()=>noBuild,()=>true)).toMatchObject({phase:"blocked",runs:1});
  expect(await confirm(async()=>pass,()=>true)).toMatchObject({phase:"passed",runs:1});
  expect(await confirm(async()=>fail,()=>true)).toMatchObject({phase:"failed",runs:2});
  expect(outcome({code:1,output:"(fail) rejects an invalid id [0.2ms]"}).signature).toBe("rejects an invalid id");
});

test("a retry passing or failing elsewhere stays red",async()=>{
  for(const again of [pass,{...fail,output:fail.output.replace("read","write")}]) {
    const runs=[fail,again];
    expect(await confirm(async()=>runs.shift()!,()=>true)).toMatchObject({phase:"inconsistent",runs:2});
  }
});

test("a zero exit cannot mask tool failures or count failed real jar ticks as working",async()=>{
  const log=(line:string)=>({code:0,output:line+"\r\n"+pass.output});
  for (const line of ["rg: crates/*: invalid path (os error 123)", "error[E0308]: mismatched types",
    "test result: FAILED. 3 passed", " 1 fail", "[00:00.1] summary probe: FAILED (exit 2)",
    "Traceback (most recent call last):", "     | Cannot find path 'input.tsv'",
    "bash: tool: command not found","The process cannot access the file because it is being used by another process"]) {
    expect(await confirm(async()=>log(line),()=>true)).toMatchObject({phase:"blocked",runs:1});
  }
  const ticks=(ok:number,failed:number)=>log("real mod /mods reply: \r\n\b\x00\x04text\x00�[MC Hyper] /mods: ticks=3 ok="+ok+" fail="+failed+" native_hits=42");
  expect(outcome(ticks(0,12))).toMatchObject({phase:"blocked",message:expect.stringContaining("0/12")});
  expect(outcome(ticks(9,3)).phase).toBe("blocked");
  expect(outcome(ticks(12,0)).phase).toBe("passed");
  expect(outcome(log("real mod /mods reply: [MC Hyper] /mods: ticks=3 ok=4 fail=0")).phase).toBe("passed");
  expect(outcome(log("real mod /mods reply: truncated")).phase).toBe("blocked");
  expect(outcome(log("SKIP real tick: no mod")).message).toContain("probes skipped");
  expect(outcome(log("negative control ticks=3 ok=0 fail=12")).phase).toBe("passed");
});

test("a cancelled suite retains earlier failures and a partial layout is never green",async()=>{
  for (const code of [101,130]) {
    const abort = code===101 ? "fatal runtime error: stack overflow, aborting" : "compute: stop requested";
    const result = await confirm(async()=>({code,output:fail.output+"\n"+abort}),()=>true);
    expect(result).toMatchObject({phase:"blocked",runs:1});
    expect(result.message).toContain(abort);
    expect(result.message).toContain("path::read");
  }
  const layout = "real fixture block-state materialization: clinits=2/2\n"+pass.output;
  expect(inspectLog(layout,true).phase).toBe("blocked");
  const server = "real mod /mods reply: [MC Hyper] /mods: ticks=1 ok=1 fail=0\n"+layout;
  expect(inspectLog(server,true).phase).toBe("blocked");
  const both = "real mod jar direct tick: registered=4 ok=4 fail=0\n"+server;
  for (const counts of ["registered=4 ok=0 fail=4","registered=4 ok=3 fail=0","truncated"]) {
    expect(inspectLog("real mod jar direct tick: "+counts+"\n"+server,true).phase).toBe("blocked");
  }
  expect(inspectLog("SKIP real tick: missing jar\n"+both,true).phase).toBe("blocked");
  expect(inspectLog(both,true).phase).toBe("passed");
  expect(inspectLog("SKIP real_test\n"+both,true).phase).toBe("blocked");
  expect(inspectLog(both+"\ncompute: exit 101 on pc")).toMatchObject({phase:"blocked",recordedExit:101});
  expect(outcome({code:0,output:layout}).phase).toBe("passed");
  expect(outcome({code:0,output:layout.replace("2/2","1/2")}).phase).toBe("blocked");
  expect(outcome({code:0,output:"materialize block: supplier.get() -> Ok(Err(missing))\n"+layout}).phase).toBe("blocked");
});

test("a second edit supersedes a green result and preserves the union of changed suites",async()=>{
  const edits=new Changes();
  edits.add(src);
  const first=edits.snapshot();
  expect(edits.add(".runs/edit-check-watch/latest.json")).toBeFalse();
  expect(await confirm(async()=>{
    edits.add("crates/mchyper-server/tests/live_mod_be_tick_e2e.rs");
    return pass;
  },first.current)).toMatchObject({phase:"superseded",runs:1});
  first.clear();
  const next=edits.snapshot();
  const root=mkdtempSync(join(tmpdir(),"edit-plan-"));
  try {
    mkdirSync(join(root,"crates/mchyper-jvmrt/src"),{recursive:true});
    mkdirSync(join(root,"crates/mchyper-server/src"),{recursive:true});
    mkdirSync(join(root,"crates/mchyper-server/tests"),{recursive:true});
    writeFileSync(join(root,"crates/mchyper-jvmrt/src/lib.rs"),"");
    writeFileSync(join(root,"crates/mchyper-server/src/lib.rs"),"");
    writeFileSync(join(root,"crates/mchyper-server/tests/live_mod_be_tick_e2e.rs"),"");
    const jobs=plan(root,next.files);
    expect(jobs[0]).toContain("mchyper-jvmrt");
    expect(jobs[0]).toContain("mchyper-server");
    expect(jobs[1]).toContain("live_mod_be_tick_e2e");
  } finally {
    rmSync(root,{recursive:true,force:true});
  }
  next.clear();
  expect(edits.files.size).toBe(0);
});

test("real file events reject a collision then clear it after a corrected save",async()=>{
  const root=mkdtempSync(join(tmpdir(),"edit-events-"));
  const edit=new Changes();
  const path=join(root,src);
  let stop=async()=>{};
  try {
    for(const dir of ["tools","lib","crates/mchyper-jvmrt/src"])mkdirSync(join(root,dir),{recursive:true});
    const untouched=join(root,"tools","unchanged.test.ts");
    writeFileSync(untouched,"unchanged");
    let next=Promise.withResolvers<number>();
    stop=await watchEdits(root,edit,()=>next.resolve(runtimeContracts(sourceFiles(root)).errors.length),e=>next.reject(e));
    writeFileSync(untouched,"unchanged");
    const text="pub const CLASS_ONE: ClassId = ClassId(1);\npub const CLASS_TWO: ClassId = ClassId(1);";
    for(let i=0;i<12;i++) {
      const first=edit.snapshot();
      next=Promise.withResolvers<number>();
      const save=i%2 ? text.replace("TWO: ClassId = ClassId(1)","TWO: ClassId = ClassId(2)") : text;
      if (i%4<2) writeFileSync(path,save);
      else {
        writeFileSync(path+".tmp",save);
        renameSync(path+".tmp",path);
      }
      expect(await next.promise).toBe(i%2 ? 0 : 1);
      expect(first.current()).toBeFalse();
      expect(edit.snapshot().files).toEqual([src]);
    }
  } finally {
    await stop();
    rmSync(root,{recursive:true,force:true});
  }
});

test("compute's elapsed-time line prefix does not hide a routed job's result",()=>{
  const routed = "[+   0.6s] compute: placed on fleet\n[+  26.8s] test result: ok. 128 passed; 0 failed; 35 ignored\n";
  expect(outcome({code:0,output:routed}).phase).toBe("passed");
  const failed = "[+  26.8s] test tests::x ... FAILED\n[+  26.9s] test result: FAILED. 127 passed; 1 failed\n";
  expect(outcome({code:101,output:failed})).toMatchObject({phase:"failed",signature:"tests::x"});
});

test("watcherCommand prefers native edit-watch --events and falls back to Node when forced or absent",()=>{
  const prevRuntime = process.env.EDIT_WATCH_RUNTIME;
  const prevPath = process.env.PATH;
  try {
    delete process.env.EDIT_WATCH_RUNTIME;
    const native = which("edit-watch");
    if (native) {
      expect(watcherCommand(ROOT)).toEqual([native, "--events", "--root", ROOT]);
    }
    process.env.EDIT_WATCH_RUNTIME = "node";
    const forced = watcherCommand(ROOT);
    expect(forced[0]).toBe("node");
    expect(forced[1]).toEndWith("edit-events.mjs");

    delete process.env.EDIT_WATCH_RUNTIME;
    process.env.PATH = "";
    const missing = watcherCommand(ROOT);
    expect(missing[0]).toBe("node");
    expect(missing[1]).toEndWith("edit-events.mjs");
  } finally {
    if (prevRuntime === undefined) delete process.env.EDIT_WATCH_RUNTIME;
    else process.env.EDIT_WATCH_RUNTIME = prevRuntime;
    if (prevPath === undefined) delete process.env.PATH;
    else process.env.PATH = prevPath;
  }
});
