import {expect,test} from "bun:test";
import {mkdirSync,mkdtempSync,renameSync,rmSync,writeFileSync} from "node:fs";
import {tmpdir} from "node:os";
import {join} from "node:path";
import {Changes, confirm, outcome, plan, runtimeContracts, sourceFiles, watchEdits} from "./edit-check";
import {ROOT} from "./machine";

const pass={code:0,output:"test result: ok. 65 passed; 0 failed; 12 ignored;"};
const fail={code:101,output:"test path::read ... FAILED\nthread 'path::read' panicked at src/path.rs:12:1:"};
const noBuild={code:101,output:"error[E0308]: mismatched types"};
const src="crates/mchyper-jvmrt/src/mod_shims.rs";

test("an edited test uses an exact path even when several files share its suffix",()=>{
  const jobs=plan(ROOT,["lib/run.test.ts"]);
  expect(jobs.at(-1)).toEqual(["bun","test","./lib/run.test.ts"]);
});

test("actual runtime literal bindings, class aliases, malformed arrays and overloads",()=>{
  const real=runtimeContracts(sourceFiles(ROOT));
  expect(real.ids).toBeGreaterThan(0);
  expect(real.methods).toBeGreaterThan(0);
  expect(real.errors).toEqual([]);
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
  const jobs=plan(ROOT,next.files);
  expect(jobs[0]).toContain("mchyper-jvmrt");
  expect(jobs[0]).toContain("mchyper-server");
  expect(jobs[1]).toContain("live_mod_be_tick_e2e");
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
    let next=Promise.withResolvers<number>();
    stop=await watchEdits(root,edit,()=>next.resolve(runtimeContracts(sourceFiles(root)).errors.length),e=>next.reject(e));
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
    }
  } finally {
    await stop();
    rmSync(root,{recursive:true,force:true});
  }
});
