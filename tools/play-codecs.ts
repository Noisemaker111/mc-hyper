import { neoClasspath } from "./parity/neo-classpath";
import { join, resolve, delimiter } from "node:path";
import { homedir } from "node:os";
import { mkdtempSync } from "node:fs";
import assert from "node:assert/strict";

const root=resolve(import.meta.dir,"..");
const cp=await neoClasspath(join(homedir(),"curseforge/minecraft/Install"),resolve(process.argv[2]));
const manifest=await Bun.file(join(root,"../mc-client-hyper/fixtures/golden/tier1/manifest.json")).json();
for (const entry of manifest.jars) {
  const jar=resolve(process.argv[3],entry.file);
  assert.equal(new Bun.CryptoHasher("sha256").update(await Bun.file(jar).bytes()).digest("hex"),entry.sha256);
  cp.push(jar);
}
const cwd=mkdtempSync(join(root,".runs/play-codecs-"));
console.log(cwd);
const result=Bun.spawnSync(["java","-cp",cp.join(delimiter),join(root,"tools/parity/StockPlay.java"),resolve(process.argv[4])],{cwd,stdout:"inherit",stderr:"inherit"});
assert.equal(result.exitCode,0);
const file=join(cwd,"play.json");
const rows=await Bun.file(file).json();
assert.equal(rows.length,12);
assert.equal(new Set(rows.map((r:{id:string})=>r.id)).size,12);
console.log("Java verified",rows.length,"decodes and truncation controls,",rows.filter((r:{stockReencoded:boolean})=>r.stockReencoded).length,"re-encodes");
const rust=Bun.spawnSync(["cargo","run","--locked","-q","-p","horizon-mmt-net","--example","play_codecs","--",file,join(cwd,"rust.json")],{cwd:resolve(root,"../mc-client-hyper"),stdout:"inherit",stderr:"inherit"});
assert.equal(rust.exitCode,0);
const verify=Bun.spawnSync(["java","-cp",cp.join(delimiter),join(root,"tools/parity/StockPlay.java"),resolve(process.argv[4]),join(cwd,"rust.json")],{cwd,stdout:"inherit",stderr:"inherit"});
assert.equal(verify.exitCode,0);
console.log("Stock decoded all Horizon replies with identical fields and no trailing data");
