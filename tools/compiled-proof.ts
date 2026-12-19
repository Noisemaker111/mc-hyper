// Compare original class bodies in Java and the Rust loader with failing controls.
import { indexDemand } from "./api-demand.ts";
import { mmtNames } from "./parity/mmt-names.ts";
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readdirSync } from "node:fs";
import { homedir } from "node:os";
import { delimiter, join, resolve } from "node:path";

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
const probes = ["DispatchFixture", "StateFixture", "IndexOfFixture"];
exec("javac", "-d", classes, ...[...probes, "CompiledCalls", "IsolateCalls"].map(name => join(source, name + ".java")));
const stacks = Bun.argv[2] === "--stacks";
const predicates = stacks && Bun.argv[3] ? resolve(Bun.argv[3]) : null;
let predicateCalls = 0;
if (Bun.argv[2] && !stacks) {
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
let rows = exec("java", "-cp", classes, "CompiledCalls", ...probes);
if (stacks) {
  const game = join(homedir(), ".mmt/game/1.21.1");
  const named = join(game, "minecraft-1.21.1-named.jar");
  const hash = new Bun.CryptoHasher("sha256").update(await Bun.file(named).bytes()).digest("hex");
  assert.equal(hash, "9bd927a24ab62f15caa9caa6db13d98317169100dc12595637cf93b7f83e7b3e");
  const libs = join(game, "libraries");
  // The remapped classes jar omits version.json and the bootstrap language bundle.
  const resources = join(game, "client.jar");
  assert.equal(new Bun.CryptoHasher("sha1").update(await Bun.file(resources).bytes()).digest("hex"),
    "30c73b1c5da787909b2f73340419fdf13b9def88");
  const cp = [classes, named, resources, ...readdirSync(libs, {recursive:true})
    .filter(f => f.endsWith(".jar")).sort().map(f => join(libs, f))].join(delimiter);
  exec("javac", "-proc:none", "-cp", cp, "-d", classes, join(source, "StackFixture.java"), join(source, "StockRegistries.java"));
  if (predicates) {
    const names = mmtNames(root, classes, "ApiDemand", "StackPredicates");
    exec(...names.compile);
    console.log(exec("java", "-cp", names.classpath, "StackPredicates", predicates).trim());
    const bodies = (await Bun.file(join(run, "predicates.tsv")).text()).trim().split(/\r?\n/);
    assert(bodies.length && bodies.every(line => /^predicate\d+\t[0-9a-f]{64}\t/.test(line)));
    predicateCalls = bodies.length * 4;
  }
  exec("java", "-Xmx512m", "-cp", cp, "StackFixture", ...(predicates ? ["predicates.tsv"] : []));
  const stockItems = await Bun.file(join(run, "items.txt")).text();
  const bindings = join(root, "crates/mchyper-jvmrt/src/item_fields_1_21_1.txt");
  assert(new Set(stockItems.trimEnd().split("\n")).size > 1, "Missing stock item identities");
  assert.equal((await Bun.file(bindings).text()).replaceAll("\r\n", "\n"), stockItems,
    "Stock item fields changed. Inspect " + join(run, "items.txt"));
  const keys = join(root, "crates/mchyper-jvmrt/src/registry_keys_1_21_1.tsv");
  assert.equal((await Bun.file(keys).text()).replaceAll("\r\n", "\n"),
    await Bun.file(join(run, "registry-keys.tsv")).text(), "Stock registry keys changed");
  const calls = await Bun.file(join(run, "stack.tsv")).text();
  for (const table of ["builtin_registries_1_21_1.tsv", "creative_tabs_1_21_1.tsv"]) {
    const saved = await Bun.file(join(root, "crates/mchyper-jvmrt/src", table)).text();
    assert.equal(saved.replaceAll("\r\n", "\n"), await Bun.file(join(run, table)).text(),
      "Stock registry field identities changed in " + table);
  }
  assert.equal(calls.trimEnd().split("\n").length, 39 + predicateCalls);
  rows += calls;
  probes.push("StackFixture");
  await Bun.write(join(run, "origin.txt"), "named 1.21.1 " + hash);
}
const lines = rows.trimEnd().split(/\r?\n/);
const changes = new Set<string>();
const stock = lines.filter(line => line.startsWith("Isolated\t"));
if (probes.includes("Isolated")) {
  const origins = (await Bun.file(join(classes, "origins.tsv")).text()).trim().split(/\r?\n/);
  const compared = new Map<string, number>();
  for (const line of stock) {
    const [, name, , , , state] = line.split("\t");
    compared.set(name, 1 + (compared.get(name) ?? 0));
    if (state.startsWith("fields:") && state.slice(7).split(",").some((field, index) =>
      Number(field.split("=")[1]) !== 17 + index)) changes.add(name);
  }
  assert.equal(compared.size, origins.length);
  for (const origin of origins) assert.equal(compared.get(origin.split("\t")[0]), 7);
  assert(changes.size > 0, "No observed stock field changes");
}
const files = readdirSync(classes).filter(name => name.endsWith(".class") && probes.some(probe => name.startsWith(probe)));
const cases = join(run, "calls.tsv");
await Bun.write(cases, rows);
const methods = new Set(lines.map(row => row.split("\t")[1]));
for (const name of ["bound", "captured", "read", "virtual", "callback", "collection", "interrupted", "escape", "afterThrow", "remainder", "wide",
  "iterator", "bounds", "optional", "required", "floor", "missing", "nested", "byEquality", "byIdentity"])
  assert(methods.has(name), name);
const build = Bun.spawnSync(["cargo", "build", "--locked", "--message-format=json", "-p", "mchyper-jvmrt", "-p", "mchyper-aot", "--example", "compiled_calls", "--example", "native_calls"], {cwd:root});
if (!build.success) throw Error(build.stderr.toString() + build.stdout.toString());
const outputs = build.stdout.toString().trim().split(/\r?\n/).map(line => JSON.parse(line));
const programs = ["compiled_calls", "native_calls"].map(name => {
  const artifact = outputs.find(item => item.target?.name === name && item.executable);
  assert(artifact, "Missing replay executable " + name);
  return artifact.executable as string;
});
const replay = (binary: string, file: string, inputs = files) =>
  Bun.spawnSync([binary, file, ...inputs.map(name => join(classes, name))], {cwd: root});
console.log("Evidence", run);
const missing = join(run, "missing-provider.tsv");
await Bun.write(missing, lines.filter(line => line.startsWith("StateFixture\tmissing\t")).join("\n") + "\n");
const results: string[] = [];
for (const program of programs) {
  const result = replay(program, cases);
  assert(result.success, result.stderr.toString());
  results.push(result.stdout.toString().trim());
  console.log(results.at(-1));
  // catch(Throwable) must not turn a broken host binding into a passing call.
  const absent = replay(program, missing, files.filter(f => f !== "StateFixture$Provider.class"));
  assert(!absent.success);
  assert.match(absent.stderr.toString(), /(?:ClassNotFound|MethodNotFound).*StateFixture\$Provider/);
}
// Isolate the throw so unrelated calls cannot satisfy the fallback check.
const throwingSearch = lines.find(line => line.startsWith("IndexOfFixture\tbyEquality\t(I)I\t7\t"));
assert(throwingSearch && throwingSearch.endsWith("\tthrows:java/lang/IllegalStateException\ttrace:1"));
const search = join(run, "index-of-throw.tsv");
await Bun.write(search, throwingSearch + "\n");
const fallback = replay(programs[1], search);
assert(fallback.success, fallback.stderr.toString());
assert.match(fallback.stdout.toString(), /fallback requests=[1-9]\d*/);
console.log("indexOf throw", fallback.stdout.toString().trim());

async function reject(label: string, edit: (row: string[]) => boolean, message: RegExp) {
  const file = join(run, label + ".tsv");
  const altered = lines.map(line => line.split("\t"));
  const changed = altered.findIndex(edit);
  assert(changed >= 0, "Control unavailable: " + label);
  await Bun.write(file, altered.slice(0, changed + 1).map(row => row.join("\t")).join("\n") + "\n");
  for (const program of programs) {
    const control = replay(program, file);
    assert(!control.success);
    assert.match(control.stderr.toString(), message);
  }
}
await reject("wrong-return", r => { r[4] = String(Number(r[4]) ^ 1); return true; }, /first mismatch/);
await reject("repeated-factory", r => {
  if (r[1] !== "reflected" || r[3] !== "7") return false;
  assert.equal(r[5], "trace:10");
  r[5] = "trace:19";
  return true;
}, /state mismatch/);
await reject("wrong-exception", r => {
  if (r[4] !== "throws:java/lang/ArithmeticException") return false;
  r[4] = "throws:java/lang/IllegalArgumentException";
  return true;
}, /first mismatch/);
await reject("wrong-trace", r => {
  if (r[1] !== "interrupted") return false;
  r[5] = "trace:0";
  return true;
}, /state mismatch/);
await reject("repeated-comparison", r => {
  if (r.join("\t") !== throwingSearch) return false;
  r[5] = "trace:2";
  return true;
}, /state mismatch/);
if (stacks) await reject("wrong-stack", r => {
  if (r[1] !== "spend" || r[3] !== "1") return false;
  r[4] = String(Number(r[4]) ^ 1);
  return true;
}, /first mismatch/);
if (stacks) await reject("wrong-key", r => {
  if (r[1] !== "registryKey" || r[3] !== "1") return false;
  r[4] = String(Number(r[4]) ^ 8);
  return true;
}, /first mismatch/);
if (stacks) await reject("wrong-registry", r => {
  if (r[1] !== "mapped" || r[3] !== "2") return false;
  r[4] = String(Number(r[4]) ^ 4);
  return true;
}, /first mismatch/);
if (stacks) await reject("wrong-payload", r => {
  if (r[1] !== "payload" || r[3] !== "1") return false;
  assert.equal(r[4], "9");
  r[4] = "11";
  return true;
}, /first mismatch/);
if (stacks) await reject("wrong-location", r => {
  if (r[1] !== "location" || r[3] !== "4") return false;
  assert.equal(r[4], "34");
  r[4] = "15";
  return true;
}, /first mismatch/);
if (stacks) await reject("repeated-callback", r => {
  if (r[1] !== "configure" || r[3] !== "2") return false;
  assert.equal(r[5], "trace:123");
  r[5] = "trace:1233";
  return true;
}, /state mismatch/);
if (predicates) await reject("wrong-predicate", r => {
  if (r[0] !== "StackFixture$Predicates" || r[4] !== "1") return false;
  r[4] = "0";
  return true;
}, /first mismatch/);
if (probes.includes("Isolated")) await reject("wrong-receiver", r => {
  if (!r[5].startsWith("fields:")) return false;
  r[5] = r[5].replace(/=-?\d+/, n => "=" + (Number(n.slice(1)) ^ 1));
  return true;
}, /state mismatch/);
console.log("Both loaders rejected missing providers, changed outcomes and changed state");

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

const receipt = {
  side: stacks ? "stacks" : Bun.argv[3] ?? "fixtures", stockCalls: stock.length, predicateCalls, fixtureCalls: lines.length - stock.length - predicateCalls,
  writersWithChanges: changes.size,
  oracleSha256: new Bun.CryptoHasher("sha256").update(rows).digest("hex"),
  bytecode: results[0], nativeFirst: results[1],
  controls: ["missing provider", "wrong return", "wrong exception", "wrong trace", "repeated comparison", "repeated factory",
    ...(stacks ? ["wrong stack", "wrong key", "wrong registry", "wrong location", "wrong payload", "repeated callback"] : []), ...(predicates ? ["wrong predicate"] : []), ...(stock.length ? ["wrong receiver"] : []), "changed hierarchy", "overload", "damaged report"],
};
await Bun.write(join(run, "replay.json"), JSON.stringify(receipt, null, 2));
console.log("Verified", receipt.stockCalls, "stock integer calls,", receipt.predicateCalls,
  "isolated item calls and", receipt.writersWithChanges, "observed field writers");
