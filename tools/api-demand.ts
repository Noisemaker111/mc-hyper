// Inspect compiled dependencies without starting the game or loading any mod.
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readdirSync, statSync, renameSync } from "node:fs";
import { join, resolve } from "node:path";
const root = resolve(import.meta.dir, "..");
const source = join(root, "tools/parity/ApiDemand.java");
const cache = join(root, ".runs");
const reports = ["inputs.tsv", "registry.tsv", "dynamic.tsv", "possible.tsv", "demand.tsv", "duplicates.txt", "summary.txt"];
async function digest(path: string) {
  const hash = new Bun.CryptoHasher("sha256");
  for await (const bytes of Bun.file(path).stream()) hash.update(bytes);
  return hash.digest("hex");
}
async function receipts(dir: string) {
  const hashes: string[] = [];
  for (const file of reports) hashes.push(await digest(join(dir, file)));
  return hashes;
}
function exec(...cmd: string[]) {
  const p = Bun.spawnSync(cmd, {cwd:root});
  assert(p.success, p.stderr.toString() + p.stdout.toString());
  return p.stdout.toString();
}

export async function indexDemand(inputs: string[], base = cache) {
  const files = inputs.map(input => resolve(input)).flatMap(path => statSync(path).isDirectory()
    ? readdirSync(path).filter(f => /\.jar$/i.test(f)).sort().map(f => join(path, f)) : [path]);
  assert(files.length && files.every(f => !/[\r\n\t]/.test(f)), "Supply jars or directories containing jars");
  mkdirSync(base, {recursive:true});
  const start = performance.now();
  const key = new Bun.CryptoHasher("sha256").update(await Bun.file(source).bytes())
    .update(exec("java", "--version")).digest("hex");
  const index = join(base, "cache", key);
  const classes = join(index, "classes");
  if (!Bun.file(join(classes, "ApiDemand.class")).size)
    exec("javac", "-d", classes, source);
  const shims = exec("cargo", "run", "--locked", "-q", "-p", "mchyper-jvmrt", "--example", "compiled_calls", "--", "--registry");
  const inputsKey = new Bun.CryptoHasher("sha256").update(key).update(shims);
  const hashes = new Map<string, string>();
  for (const file of files) {
    const hash = await digest(file);
    inputsKey.update(JSON.stringify([file, hash]));
    if (!hashes.has(hash)) hashes.set(hash, file);
  }
  const receipt = join(index, inputsKey.digest("hex") + ".json");
  if (await Bun.file(receipt).exists()) {
    const saved = await Bun.file(receipt).json();
    assert.deepEqual(await receipts(saved.out), saved.hashes, "Changed demand report");
    const summary = "reused verified report in " + Math.round(performance.now() - start) + " ms";
    console.log(saved.out, summary);
    return {out: saved.out as string, summary};
  }
  const out = mkdtempSync(join(base, "demand-"));
  const registry = join(out, "registry.tsv");
  await Bun.write(registry, shims);
  const list = join(out, "jars.txt");
  await Bun.write(list, files.join("\n"));
  const summary = exec("java", "-cp", classes, "ApiDemand", index, out, list, registry).trim();
  await Bun.write(join(out, "summary.txt"), key + "\n" + summary + "\n");
  const manifest = (await Bun.file(join(out, "inputs.tsv")).text()).trimEnd().split("\n");
  assert.deepEqual(manifest, [...hashes].map(([hash, file], i) => [i+1, hash, file].join("\t")), "Jar set changed during indexing");
  const tmp = join(out, "receipt.tmp");
  await Bun.write(tmp, JSON.stringify({out, hashes:await receipts(out)}));
  renameSync(tmp, receipt);
  console.log(out, summary, "total_ms=" + Math.round(performance.now() - start));
  return {out, summary};
}
if (import.meta.main) await indexDemand(Bun.argv.slice(2));
