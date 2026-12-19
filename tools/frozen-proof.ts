// Decode every captured stock NeoForge frozen registry through the pinned 21.1.268 codecs.
// Usage: bun tools/frozen-proof.ts [NeoProbe.json] [api-run] [install] [out-dir]

import assert from "node:assert/strict";
import { neoClasspath } from "./parity/neo-classpath";
import { mkdirSync, mkdtempSync } from "node:fs";
import { homedir } from "node:os";
import { delimiter, join, resolve } from "node:path";

const root = resolve(import.meta.dir, "..");
assert.ok(process.argv[2] && process.argv[3], "expected NeoProbe.json and verified API run");
const probePath = resolve(process.argv[2]);
const run = resolve(process.argv[3]);
assert.ok(await Bun.file(probePath).exists(), `NeoProbe capture not found: ${probePath}`);
const verified = await Bun.file(join(run, "verified.json")).json();
assert.equal(verified.pins["server.jar"], "59353fb40c36d304f2035d51e7d6e6baa98dc05c");
const install = resolve(process.argv[4] ?? join(homedir(), "curseforge/minecraft/Install"));
const cp = await neoClasspath(install,run);

// Separate temporary output directory per run; the capture and api run stay read-only.
mkdirSync(join(root, ".runs"), { recursive: true });
const outDir = process.argv[5]
  ? resolve(process.argv[5])
  : mkdtempSync(join(root, ".runs/frozen-"));
mkdirSync(outDir, { recursive: true });


const stock = Bun.spawnSync(["java", "-cp", cp.join(delimiter), join(root, "tools/parity/StockFrozen.java"), probePath],
  {cwd:outDir, stdout:"pipe", stderr:"pipe"});
assert.equal(stock.exitCode, 0, stock.stderr.toString() + "\n" + stock.stdout.toString().slice(0, 2000));
const payload = JSON.parse(stock.stdout.toString());
const outPath = join(outDir, "frozen.json");
await Bun.write(outPath, JSON.stringify(payload, null, 2) + "\n");

assert.equal(payload.schema, "neoforge-frozen-registry/1");
assert.equal(payload.neoforge, "21.1.268");
assert.equal(payload.sync_start.matches_frozen, true, "sync_start announced set must equal frozen set");
assert.equal(payload.roundtrip.semantic, payload.roundtrip.frozen_packets, stock.stderr.toString());
const registryNames = Object.keys(payload.registries);
assert.equal(registryNames.length, payload.source.frozen_registry_packets);
assert.equal(payload.totals.registries, registryNames.length);
assert.deepEqual([...registryNames].sort(), registryNames, "registries must be name-sorted");

let ids = 0;
let aliases = 0;
const oakPlanks: Record<string, number> = {};
for (const [name, registry] of Object.entries<any>(payload.registries)) {
  assert.equal(registry.ids.length, registry.id_count, name);
  assert.equal(Object.keys(registry.aliases).length, registry.alias_count, name);
  const names = new Set<string>();
  let previous = -1;
  for (const entry of registry.ids) {
    assert.ok(Number.isInteger(entry.id) && entry.id >= 0, `${name} bad id ${entry.id}`);
    assert.ok(entry.id > previous, `${name} ids must ascend by numeric id`);
    previous = entry.id;
    assert.ok(!names.has(entry.name), `${name} duplicate id name ${entry.name}`);
    names.add(entry.name);
    if (entry.name === "minecraft:oak_planks") oakPlanks[name] = entry.id;
  }
  for (const target of Object.values(registry.aliases) as string[]) {
    assert.ok(names.has(target), `${name} alias target missing from ids: ${target}`);
  }
  ids += registry.ids.length;
  aliases += registry.alias_count;
}
assert.equal(ids, payload.totals.ids);
assert.equal(aliases, payload.totals.aliases);
assert.ok("minecraft:item" in oakPlanks && "minecraft:block" in oakPlanks, `oak_planks missing: ${JSON.stringify(oakPlanks)}`);
assert.equal(payload.alias_control.roundtrip, true, "synthetic alias must survive snapshot round-trip");
assert.deepEqual(payload.alias_control.aliases, {"probe:old": "probe:thing"});
assert.deepEqual(payload.alias_control.ids, [{id: 5, name: "probe:thing"}]);
assert.ok(payload.malformed.length >= 6, "malformed controls missing");
for (const control of payload.malformed) {
  assert.equal(control.status, "rejected", `malformed control accepted: ${control.name}`);
}

console.log(JSON.stringify({
  command: `bun tools/frozen-proof.ts ${probePath} ${run} ${install} ${outDir}`,
  schema: payload.schema,
  registries: registryNames.length,
  ids,
  aliases,
  oak_planks: oakPlanks,
  frozen_packets: payload.source.frozen_registry_packets,
  sync_start_matches_frozen: payload.sync_start.matches_frozen,
  roundtrip_exact_bytes: payload.roundtrip.exact_bytes,
  roundtrip_semantic: payload.roundtrip.semantic,
  malformed_rejected: payload.malformed.map((control: any) => control.name),
  output: outPath,
}));
