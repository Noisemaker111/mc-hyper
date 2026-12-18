import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { homedir } from "node:os";
import { delimiter, join, resolve } from "node:path";

const root = resolve(import.meta.dir, "..");
const run = resolve(process.argv[2] ?? "");
const verified = await Bun.file(join(run, "verified.json")).json();
assert.equal(verified.pins["server.jar"], "59353fb40c36d304f2035d51e7d6e6baa98dc05c");
const install = resolve(process.argv[3] ?? join(homedir(), "curseforge/minecraft/Install"));
const libs = join(install, "libraries");
const version = "neoforge-21.1.268";
const manifest = await Bun.file(join(install, "versions", version, version + ".json")).json();
const nf = join(libs, "net/neoforged/neoforge/21.1.268", version);
const cp: string[] = [];
async function add(file: string, hash: string) {
  const bytes = await Bun.file(file).bytes();
  assert.equal(createHash(hash.length === 40 ? "sha1" : "sha256").update(bytes).digest("hex"), hash, file);
  cp.push(file);
}
await add(nf + "-client.jar", "374997701b28d3c9374d5dd5fa8bdd96e4143a6786ccba660246b4451a0be23d");
await add(nf + "-universal.jar", "e6fcccbf378ebe0c8a400292f92f5308429ec18b620a024e5eb3a8801f5e43d5");
await add(join(libs, "net/minecraft/client/1.21.1-20240808.144430/client-1.21.1-20240808.144430-srg.jar"),
  "a649bd3ce77f122d0f83ae1b37b4b303e662470f928b9bee5fbc76580805ffd4");
for (const line of (await Bun.file(join(run, "META-INF/libraries.list")).text()).trim().split(/\r?\n/)) {
  const [sha,,path] = line.split("\t");
  await add(join(run, "META-INF/libraries", path), sha);
}
for (const lib of manifest.libraries) {
  const artifact = lib.downloads?.artifact;
  if (!artifact?.path || !artifact.sha1 || !/^[a-f0-9]{40}$/.test(artifact.sha1)) continue;
  const file = join(libs, artifact.path);
  if (!cp.includes(file) && await Bun.file(file).exists()) await add(file, artifact.sha1);
}
const stock = Bun.spawnSync(["java", "-cp", cp.join(delimiter), join(root, "tools/parity/StockChannels.java")],
  {cwd:run, stdout:"pipe", stderr:"pipe"});
assert.ok(stock.success, stock.stderr.toString());
const vectors = stock.stdout.toString().split(/\r?\n/).filter(line => line.startsWith("VECTOR "));
assert.equal(vectors.length, 23);
const path = join(run, "channels.tsv");
await Bun.write(path, vectors.join("\n") + "\n");
const rust = Bun.spawnSync(["cargo", "run", "--locked", "-q", "-p", "horizon-mmt-net", "--example",
  "stock_channels", "--", path], {cwd:resolve(root, "../mc-client-hyper"), stdout:"pipe", stderr:"pipe"});
assert.ok(rust.success, rust.stderr.toString());
console.log(rust.stdout.toString().trim());
