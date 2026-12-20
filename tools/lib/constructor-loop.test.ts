import {expect, test} from "bun:test";
import {mkdtempSync, rmSync} from "node:fs";
import {tmpdir} from "node:os";
import {join} from "node:path";
import {loadRun, losses, replayArgs, review, sameInputs} from "./constructor-loop";
import {attempts, platformErrors, progress, summarize} from "./constructor-results";

const keys = ["1\tFirst","1\tOther","2\tThird","3\tFourth"];
const make = (rows: string[], errors="") => ({
  rows: attempts(rows.map((s,i) => keys[i]+"\tmod\t()V\t"+s).join("\n"),keys.slice(0,rows.length)), errors,
});
const write = "minecraft:block=probe:block";
const ok = "returned\t\t";
const failed = "failed\tmissing method\t";
const base = make([ok+write, ok, ok, failed+write]);
const last = make([failed, failed, ok, failed], "2\tThird\tPlatform\tinit failed\n");

test("overlapping losses count one caller and replay against the original pins", () => {
  const diff = losses(base,last);
  expect(diff.rows).toHaveLength(4);
  expect(diff).toMatchObject({returns:2,clean:3,writers:2,missing:2});
  const mode = {execution:"enums",interpreter:true,support:["game/Outer$Type"]};
  const run = {dir:"some folder",mode};
  expect(replayArgs(run,diff,"index")).toEqual(["index","--compare","some folder","--interpreter",
    "--execute-enums","--support-class","game/Outer$Type","--match","missing method","--match","Platform: init failed"]);
  expect(replayArgs(run,diff,"index","Platform").slice(-2)).toEqual(["--match","Platform: init failed"]);
  expect(() => replayArgs(run,diff,"index","typo")).toThrow("No matching");
  expect(() => replayArgs(run,losses(base,make([ok,ok,ok,failed+write])),"index")).toThrow("complete comparison");
});

test("a focused check cannot clear omitted callers or hide a lost write behind a return", () => {
  const checked = review(base,last,make([ok,ok]));
  expect(checked.covered).toBe(2);
  expect(checked.resolved).toEqual(["1\tOther"]);
  expect(checked.now.missing).toBe(1);
  expect(review(base,base,last).introduced).toEqual(keys);
  const wrong = make([ok]);
  wrong.rows[0].descriptor = "(I)V";
  expect(() => review(base,last,wrong)).toThrow("different constructors");
  wrong.rows[0].owner = "wrong";
  expect(() => review(base,last,wrong)).toThrow("Unknown");
});

test("read a real report shape and reject mismatched pins or incomplete results", async () => {
  const root = mkdtempSync(join(tmpdir(),"constructor-loop-"));
  const put = (file:string, text:string) => Bun.write(join(root,file),text);
  const sha = (s:string) => new Bun.CryptoHasher("sha256").update(s).digest("hex");
  try {
    const inputs = "1\t"+sha("fixture")+"\tfixture.jar\n";
    const row = keys[0]+"\tmod\t()V\t"+ok+write;
    const rows = attempts(row,[keys[0]]);
    const report = {inputDigest:sha(inputs),libraryDigest:sha(""),
      progress:progress(summarize(rows,1),platformErrors("",rows))};
    await Promise.all([put("report.json",JSON.stringify(report)),put("inputs.tsv",inputs),
      put("libraries.tsv",""),put("selected.tsv",keys[0]),put("attempts.tsv",row),put("initializers.tsv","")]);
    const run = await loadRun(root);
    expect(run.rows[0].writes).toEqual([write]);
    await put("first-batch.txt","1\n");
    await expect(loadRun(root)).rejects.toThrow("Unexpected first batch");
    await put("report.json",JSON.stringify({...report,firstBatch:["files"],firstBatchDigest:sha("2\n")}));
    await expect(loadRun(root)).rejects.toThrow("Changed first batch");
    rmSync(join(root,"first-batch.txt"));
    await put("report.json",JSON.stringify(report));
    await put("nested/selected.tsv","unknown\n");
    await expect(loadRun(root)).rejects.toThrow("Separate nested provider experiments");
    rmSync(join(root,"nested","selected.tsv"));
    const event = "1\tFirst\tSystem\tmissing";
    const suppressed = platformErrors(event,rows);
    const pinned = {...report,progress:progress(summarize(rows,1),suppressed),
      attemptsDigest:sha(row), initializersDigest:sha(event)};
    await put("report.json",JSON.stringify(pinned));
    await put("initializers.tsv",event);
    expect((await loadRun(root)).suppressed.returned).toBe(1);
    await put("initializers.tsv",event.replace("missing","changed"));
    await expect(loadRun(root)).rejects.toThrow("Changed initializer observations");
    await put("initializers.tsv",event);
    await put("attempts.tsv",row.replace(write,"other"));
    await expect(loadRun(root)).rejects.toThrow("Changed constructor observations");
    await put("attempts.tsv",row);
    await put("initializers.tsv","");
    await put("report.json",JSON.stringify(report));
    for (const name of ["libraries","inputs","declarations"])
      expect(() => sameInputs(run,{...run,[name]:"different"})).toThrow("Different "+name);
    await put("enum.tsv","game/Kind\t"+sha("class"));
    await expect(loadRun(root)).rejects.toThrow("Missing transformation");
    const transformation = {owner:"game/Kind",classDigest:sha("class"),values:["VALUE A 0 a","VALUE B 1 b"]};
    const executable = {...report,execution:"enums",declarationDigest:sha("game"),transformation};
    await put("declarations.tsv",sha("game")+"\tgame.jar");
    await put("report.json",JSON.stringify(executable));
    await put("executable-enums.sha256",sha("other"));
    await expect(loadRun(root)).rejects.toThrow("Changed game execution pin");
    await put("executable-enums.sha256",sha("game"));
    await put("enum-values.txt",transformation.values.join("\n"));
    await put("enum.class","class");
    const transformed = await loadRun(root);
    const args = replayArgs(transformed,losses(base,last),"index");
    expect(args.slice(3,6)).toEqual(["--execute-enums","--enum-proof",root]);
    const patchedGame = {path:"patched game.jar",digest:sha("patch"),owners:["game/Support"]};
    const patched = {...executable,transformation:{...transformation,patchHash:patchedGame.digest},
      support:patchedGame.owners,patchedGame};
    await put("support-classes.txt","game/Other");
    await expect(loadRun(root)).rejects.toThrow("Unexpected support selection");
    await put("report.json",JSON.stringify(patched));
    await expect(loadRun(root)).rejects.toThrow("Changed support selection");
    await put("support-classes.txt","game/Support");
    await put("patched-game.tsv",[patchedGame.digest,patchedGame.path,"game/Other"].join("\t"));
    await expect(loadRun(root)).rejects.toThrow("Changed patched game selection");
    await put("patched-game.tsv",[patchedGame.digest,patchedGame.path,...patchedGame.owners].join("\t"));
    expect(replayArgs(await loadRun(root),losses(base,last),"index").slice(6,10))
      .toEqual(["--patched-game",patchedGame.path,"--support-class","game/Support"]);
    await put("report.json",JSON.stringify({...patched,transformation}));
    await expect(loadRun(root)).rejects.toThrow("Incorrect patched game pin");
    await put("report.json",JSON.stringify(patched));
    await put("enum.class","changed");
    await expect(loadRun(root)).rejects.toThrow("Changed transformed enum");
    for (const name of ["enum.class","enum.tsv","enum-values.txt"]) rmSync(join(root,name));
    const serverEvidence = {side:"server",path:patchedGame.path,classes:2,
      libraryDigest:report.libraryDigest,declarationDigest:executable.declarationDigest,digest:patchedGame.digest};
    const server = {...patched,transformation:undefined,
      patchedGame:{...patchedGame,serverInstall:"installation",serverEvidence}};
    await put("report.json",JSON.stringify(server));
    expect(replayArgs(await loadRun(root),losses(base,last),"index").slice(0,4))
      .toEqual(["index","--compare",root,"--same-mode"]);
    for (const bad of [{side:"client"},{classes:0},{libraryDigest:sha("wrong")},{path:"unknown.jar"}]) {
      await put("report.json",JSON.stringify({...server,patchedGame:{...server.patchedGame,
        serverEvidence:{...serverEvidence,...bad}}}));
      await expect(loadRun(root)).rejects.toThrow("Changed server patch receipt");
    }
    await put("report.json",JSON.stringify(server));
    await put("attempts.tsv","");
    await expect(loadRun(root)).rejects.toThrow("Incomplete");
    await put("libraries.tsv","wrong");
    await expect(loadRun(root)).rejects.toThrow("Changed library");
  } finally {
    rmSync(root,{recursive:true,force:true});
  }
});
