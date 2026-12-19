// Exercise compiled registry calls with stock MappedRegistry and both Rust executors.
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readdirSync } from "node:fs";
import { homedir } from "node:os";
import { delimiter, join, resolve } from "node:path";

const root = resolve(import.meta.dir, "..");
const game = join(homedir(), ".mmt/game/1.21.1");
const named = join(game, "minecraft-1.21.1-named.jar");
const sha = new Bun.CryptoHasher("sha256").update(await Bun.file(named).bytes()).digest("hex");
assert.equal(sha, "9bd927a24ab62f15caa9caa6db13d98317169100dc12595637cf93b7f83e7b3e");
const libraries = join(game, "libraries");
const cp = [named, ...readdirSync(libraries, {recursive:true}).filter(f => f.endsWith(".jar")).sort().map(f => join(libraries, f))].join(delimiter);
mkdirSync(join(root, ".runs"), {recursive:true});
const out = mkdtempSync(join(root, ".runs/registry-"));
console.log("Evidence", out);
function run(cwd: string, ...cmd: string[]) {
  const p = Bun.spawnSync(cmd, {cwd});
  assert(p.success, p.stderr.toString() + p.stdout.toString());
  return p.stdout.toString();
}
run(out, "javac", "-proc:none", "-cp", cp, "-d", out,
  ...["RegistryCalls", "RegistryOracle"].map(c => join(import.meta.dir, "parity", c + ".java")));
const lines = run(out, "java", "-Xmx384m", "-cp", "." + delimiter + cp, "RegistryOracle").trim().split(/\r?\n/);
const trace = Number(lines.find(s => s.startsWith("TRACE="))?.slice(6));
assert.equal(trace, 37);
console.log(lines.join(" "));
const cases = join(out, "calls.tsv");
await Bun.write(cases, "RegistryCalls\texercise\t()V\t\tvoid\ttrace:" + trace + "\n");
const classes = readdirSync(out).filter(f => f.startsWith("RegistryCalls") && f.endsWith(".class"));
const artifacts = run(root, "cargo", "build", "--locked", "--message-format=json", "-p", "mchyper-jvmrt", "-p", "mchyper-aot", "--example", "compiled_calls", "--example", "native_calls")
  .trim().split(/\r?\n/).map(line => JSON.parse(line));
for (const name of ["compiled_calls", "native_calls"]) {
  const exe = artifacts.find(a => a.target?.name === name && a.executable)?.executable;
  assert(exe);
  console.log(run(out, exe, cases, ...classes).trim());
}
const assets = {
  "assets/probe/blockstates/switch.json": { variants: { "": {model:"probe:block/switch"} } },
  "assets/probe/models/block/switch.json": { parent:"minecraft:block/cube_all", textures:{all:"minecraft:block/stone"} },
  "assets/probe/models/item/switch.json": { parent:"probe:block/switch" },
  "assets/probe/models/item/other.json": { parent:"minecraft:item/generated", textures:{layer0:"minecraft:item/paper"} },
  "assets/probe/models/item/decoy.json": { parent:"minecraft:item/generated", textures:{layer0:"minecraft:item/paper"} },
};
for (const [path, json] of Object.entries(assets)) await Bun.write(join(out,path), JSON.stringify(json));
for (const [jar, entry] of [["full","RegistryCalls"], ["reduced","RegistryCalls$Omitted"], ["broken","RegistryCalls$Broken"]]) {
  await Bun.write(join(out,"fabric.mod.json"), JSON.stringify({schemaVersion:1,id:"probe",version:"1.0.0",entrypoints:{main:[entry]}}));
  run(out, "jar", "cf", jar + ".jar", "fabric.mod.json", "assets", ...classes);
}
await Bun.write(join(out, "oracle.txt"), lines.join("\n") + "\n");
if (Bun.argv.includes("--horizon")) {
  const client = resolve(root, "../mc-client-hyper");
  console.log(run(client, "cargo", "run", "--locked", "-p", "horizon-mmt-cli", "--example", "registry_calls", "--", out).trim());
}
