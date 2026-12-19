// Compare original class bodies in Java and the Rust loader with failing controls.
import { indexDemand } from "./api-demand.ts";
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readdirSync } from "node:fs";
import { homedir } from "node:os";
import { join, resolve } from "node:path";

const root = resolve(import.meta.dir, "..");
const cache = join(root, ".runs");
mkdirSync(cache, {recursive: true});
const run = mkdtempSync(join(cache, "compiled-"));
const source = join(root, "tools/parity");
const classes = join(run, "classes");
function exec(...cmd: string[]) {
  const p = Bun.spawnSync(cmd, {cwd: run});
  assert(p.success, p.stderr.toString() + p.stdout.toString());
  return p.stdout.toString();
}
exec("javac", "-d", classes, join(source, "DispatchFixture.java"), join(source, "CompiledCalls.java"), join(source, "IsolateCalls.java"));
const probes = ["DispatchFixture"];
if (Bun.argv[2]) {
  const side = Bun.argv[3];
  assert(side === "client" || side === "server", "bun tools/compiled-proof.ts RUN SIDE");
  const dir = resolve(Bun.argv[2]);
  const verified = await Bun.file(join(dir, "verified.json")).json();
  assert.equal(verified.control, "wrong output rejected");
  const client = side === "client";
  const input = client ? join(homedir(), ".mmt/game/1.21.1/client.jar")
    : join(dir, "META-INF/versions/1.21.1/server-1.21.1.jar");
  const hash = client ? verified.pins["client.jar"] : (await Bun.file(join(dir, "META-INF/versions.list")).text()).split("\t")[0];
  assert.equal(new Bun.CryptoHasher(client ? "sha1" : "sha256").update(await Bun.file(input).bytes()).digest("hex"), hash);
  await Bun.write(join(run, "origin.txt"), side + " " + hash);
  console.log(exec("java", "-cp", classes, "IsolateCalls", input, classes).trim());
  probes.push("Isolated");
}
const rows = exec("java", "-cp", classes, "CompiledCalls", ...probes);
if (probes.length > 1) {
  const origins = (await Bun.file(join(classes, "origins.tsv")).text()).trim().split(/\r?\n/);
  const compared = rows.split(/\r?\n/).filter(row => row.startsWith("Isolated\t"));
  assert.equal(compared.length, origins.length * 4);
  for (const origin of origins) {
    const name = origin.split("\t")[0];
    assert.equal(compared.filter(row => row.split("\t")[1] === name).length, 4);
  }
}
const files = readdirSync(classes).filter(name => name.startsWith("DispatchFixture") && name.endsWith(".class"));
if (probes.length > 1) files.push("Isolated.class");
const cases = join(run, "calls.tsv");
await Bun.write(cases, rows);
const methods = new Set(rows.trim().split(/\r?\n/).map(row => row.split("\t")[1]));
for (const name of ["bound", "captured", "read", "virtual"]) assert(methods.has(name), name);
const args = ["cargo", "run", "--quiet", "--locked", "-p", "mchyper-jvmrt", "--example", "compiled_calls", "--"];
const replay = (file: string) => Bun.spawnSync([...args, file, ...files.map(name => join(classes, name))], {cwd: root});
console.log("Evidence", run);
const result = replay(cases);
assert(result.success, result.stderr.toString());
const wrong = join(run, "corrupt.tsv");
await Bun.write(wrong, rows.replace(/\t-?\d+(?=\r?\n)/, x => "\t" + (Number(x) ^ 1)));
const control = replay(wrong);
assert(!control.success);
assert.match(control.stderr.toString(), /first mismatch/);
console.log(result.stdout.toString().trim(), "and rejected changed output");


// Split the hierarchy across archives. A new implementation must change
// dispatch candidates without re-parsing the unchanged caller archive.
const child = "DispatchFixture$Child.class";
const parentJar = join(run, "parent.jar");
const childJar = join(run, "child.jar");
exec("jar", "--create", "--file", parentJar, ...files.filter(f => f !== child && f.startsWith("DispatchFixture"))
  .flatMap(file => ["-C", classes, file]));
exec("jar", "--create", "--file", childJar, "-C", classes, child);
const index = (paths: string[]) => indexDemand(paths, run);
const parent = await index([parentJar]);
const full = await index([parentJar, childJar]);
assert.match(full.summary, /jars=2 reused=1 /);
const possible = (out: string) => Bun.file(join(out, "possible.tsv")).text();
const override = "DispatchFixture$Child.apply:(I)I";
assert(!(await possible(parent.out)).includes(override));
const edges = await possible(full.out);
for (const receiver of ["Base", "Op"]) assert(edges.includes("DispatchFixture$" + receiver + ".apply:(I)I\t" + override));
assert(!edges.includes("(J)J"), "Overload was conflated");
const dynamic = await Bun.file(join(full.out, "dynamic.tsv")).text();
assert.match(dynamic, /HANDLE_VIRTUAL\tDispatchFixture\$Base.apply:\(I\)I/);
assert.match(dynamic, /HANDLE_STATIC\tDispatchFixture.lambda\$captured/);
const demand = await Bun.file(join(full.out, "demand.tsv")).text();
assert.match(demand, /^2\t3\t3\tdeclared\tDispatchFixture\$Base.apply:\(I\)I/m);
assert.match(demand, /registered\tjava\/lang\/invoke\/LambdaMetafactory.metafactory/);
assert.equal((await index([parentJar, childJar])).out, full.out);
await Bun.write(join(full.out, "possible.tsv"), "corrupted");
await assert.rejects(index([parentJar, childJar]), /Changed demand report/);
await Bun.write(join(full.out, "possible.tsv"), edges);
console.log("Changed archive, overload, callback and stale-report controls passed");
