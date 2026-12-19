import {expect, test} from "bun:test";
import {exec, loggedChild, readIssues} from "./run";
import {existsSync,mkdtempSync,rmSync,readFileSync,writeFileSync} from "node:fs";
import {pathToFileURL} from "node:url";
import {tmpdir} from "node:os";
import {join} from "node:path";

test("CLI entrypoints finish verification and cleanup when asynchronous inputs are missing",()=>{
  const cwd=mkdtempSync(join(tmpdir(),"missing-input-"));
  try {
    writeFileSync(join(cwd,"valid.ts"),"known line\n");
    for(const [name,...args] of [
      ["inspect-code","missing.ts:1"],
      ["inspect-code","missing.ts:1","valid.ts:1"],
      ["constructor-loop","missing-run"],
      ["pack-blockers","missing-run"],
    ]) {
      const child=Bun.spawnSync([process.execPath,join(import.meta.dir,"..","tools",name+".ts"),...args],
        {cwd,windowsHide:true,env:{...process.env,ISSUES_OFF:"1"}});
      expect(child.exitCode).toBe(name==="inspect-code" ? 3 : 1);
      expect(child.stderr.toString()).toContain("summary "+name+": FAILED");
      if(args.includes("valid.ts:1")) expect(child.stdout.toString()).toContain("1 known line");
      const dir=join(cwd,".runs",name);
      expect(existsSync(join(dir,"pid"))).toBeFalse();
      expect(JSON.parse(readFileSync(join(dir,"last.json"),"utf8")).code).toBe(child.exitCode);
    }
  } finally { rmSync(cwd,{recursive:true,force:true}); }
});

test("a narrower scope and a completed probe with findings cannot clear an issue",()=>{
  const root=mkdtempSync(join(tmpdir(),"run-scope-"));
  const ledger=join(root,"issues.jsonl");
  const kit=pathToFileURL(join(import.meta.dir,"run.ts")).href;
  try {
    writeFileSync(join(root,"probe.ts"),`import {main,verify,finding} from ${JSON.stringify(kit)};
      main("probe",async()=>{
        if(process.env.DIRTY==="1") finding("dirty results");
        await verify("probe complete",()=>process.env.OK==="1");
      },{scopeByArgs:true});`);
    const probe=(arg:string,ok:string,dirty="0")=>Bun.spawnSync([process.execPath,"probe.ts",arg],{
      cwd:root,windowsHide:true,env:{...process.env,ISSUES_OFF:"0",ISSUES_LEDGER:ledger,OK:ok,DIRTY:dirty},
    });
    expect(probe("all","0").exitCode).toBe(3);
    expect(probe("sample","1").exitCode).toBe(0);
    expect(readIssues(ledger)[0].status).toBe("open");
    expect(probe("all","1","1").stderr.toString()).toContain("completed with findings");
    expect(readIssues(ledger)[0].status).toBe("open");
    expect(probe("all","1").exitCode).toBe(0);
    expect(readIssues(ledger)[0].status).toBe("fixed");
  } finally { rmSync(root,{recursive:true,force:true}); }
});

test("the direct exit and first failure survive an inherited output handle", async () => {
  const dir = mkdtempSync(join(tmpdir(),"child-output-"));
  const file = join(dir,"proof.log");
  const grandchild = `const fs=require("node:fs");
    const signal=()=>{if(fs.existsSync("release"))process.exit(0)};
    fs.watch(".",signal);fs.writeFileSync("ready","yes");signal();setTimeout(()=>process.exit(1),7000);`;
  const child = `const fs=require("node:fs");
    const next=Bun.spawn([process.execPath,"-e",${JSON.stringify(grandchild)}],{stdout:"inherit",stderr:"inherit",stdin:"ignore"});
    next.unref();
    const finish=()=>{if(!fs.existsSync("ready"))return;
      console.error("thread probe panicked at example.rs:1");
      console.log("details\\n"+"after failure\\n".repeat(100));
      process.exit(101)};
    fs.watch(".",finish);finish();`;
  try {
    const result=await loggedChild([process.execPath,"-e",child],file,dir,process.env);
    expect(result.code).toBe(101);
    expect(result.first).toContain("example.rs:1");
    expect(result.output).toContain("details");
    expect(readFileSync(join(dir,"ready"),"utf8")).toBe("yes");
  } finally {
    await Bun.write(join(dir,"release"),"go");
    rmSync(dir,{recursive:true,force:true,maxRetries:12,retryDelay:30});
  }
});

test("inherited constructor output still checks exit status and respects quiet capture", async () => {
  const cmd = [process.execPath, "-e", 'console.log("observed"); console.error("diagnostic")'];
  const child = await exec(cmd, {inheritOutput:true});
  expect(child.code).toBe(0);
  expect(child.out).toBe("");
  for (const inheritOutput of [true, false]) {
    const {out} = await exec(cmd, {quiet:true, inheritOutput});
    expect(out).toContain("observed");
    expect(out).toContain("diagnostic");
  }
  await expect(exec([process.execPath, "-e", "process.exit(17)"], {inheritOutput:true})).rejects.toThrow("exit 17");
});
