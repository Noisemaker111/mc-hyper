// Writes blood-server/mc-proto/mod_names.blood: the game's names under Mojang's own mappings, for every Fabric
// (intermediary) name the mod layer uses. The layer is written in intermediary names; a NeoForge pack runs the game
// under Mojang's, so its calls are translated at the VM's door (`Vm.rename_game`). Real data on both sides:
//   bun tools/game-names.ts [--mojang server-mappings.txt] [--intermediary intermediary-v2.jar]   writes the file
//   bun tools/game-names.ts --check                                                                 fails if it is stale
// Only the names the layer's sources contain are kept, so the Mojang file is not copied whole.
import { existsSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join } from "node:path";

const ROOT = dirname(import.meta.dir), LAYER = join(ROOT, "blood-server/mc-proto"), OUT = join(LAYER, "mod_names.blood");
const args = process.argv.slice(2), arg = (k: string) => (args.includes(k) ? args[args.indexOf(k) + 1] : undefined);

function mojangFile(): string {
  const given = arg("--mojang");
  if (given) return given;
  const runs = join(homedir(), ".cache/mc-hyper/door-two/runs");
  for (const d of existsSync(runs) ? readdirSync(runs) : []) {
    const base = join(runs, d, "libraries/net/minecraft/server");
    for (const v of existsSync(base) ? readdirSync(base) : []) {
      const f = join(base, v, `server-${v}-mappings.txt`);
      if (existsSync(f)) return f;
    }
  }
  throw new Error("game-names: no Mojang mappings (a NeoForge pack's libraries/net/minecraft/server/*/server-*-mappings.txt); pass --mojang");
}

function tinyText(): string {
  const jar = arg("--intermediary") ?? [join(homedir(), ".cache/mc-hyper/fabric/intermediary-1.21.1-v2.jar"), join(homedir(), ".mmt/mappings/intermediary-1.21.1-v2.jar")].find(existsSync);
  if (!jar) throw new Error("game-names: no intermediary-1.21.1-v2.jar; pass --intermediary");
  return Bun.spawnSync(["unzip", "-p", jar, "mappings/mappings.tiny"]).stdout.toString();
}

// Intermediary (tiny v2, official -> intermediary).
const classOfficial = new Map<string, string>(); // intermediary class -> official class
const members: { cls: string; desc: string; off: string; inter: string; kind: string }[] = [];
let current = "";
for (const line of tinyText().split("\n")) {
  const t = line.split("\t");
  if (t[0] === "c") { classOfficial.set(t[2], t[1]); current = t[1]; }
  else if (t[0] === "" && (t[1] === "f" || t[1] === "m")) members.push({ cls: current, desc: t[2], off: t[3], inter: t[4], kind: t[1] });
}

// Mojang (ProGuard: mojang -> official).
const mojangClass = new Map<string, string>(); // official class -> mojang class (internal form)
const mojangRaw: { cls: string; line: string }[] = [];
const toOfficialClass = new Map<string, string>(); // mojang dotted -> official
let cls = "";
for (const line of readFileSync(mojangFile(), "utf8").split("\n")) {
  if (line.startsWith("#") || !line.trim()) continue;
  if (!line.startsWith(" ")) {
    const m = line.match(/^(\S+) -> (\S+):$/);
    if (m) { cls = m[2].replaceAll(".", "/"); mojangClass.set(cls, m[1].replaceAll(".", "/")); toOfficialClass.set(m[1], cls); }
  } else mojangRaw.push({ cls, line: line.trim() });
}
const PRIMS: Record<string, string> = { int: "I", long: "J", float: "F", double: "D", boolean: "Z", byte: "B", short: "S", char: "C", void: "V" };
function officialType(t: string): string {
  let dims = 0;
  while (t.endsWith("[]")) { dims++; t = t.slice(0, -2); }
  const base = PRIMS[t] ?? `L${toOfficialClass.get(t) ?? t.replaceAll(".", "/")};`;
  return "[".repeat(dims) + base;
}
const mojangField = new Map<string, string>(), mojangMethod = new Map<string, string>(); // `cls.official` / `cls.official+desc` -> mojang name
for (const { cls, line } of mojangRaw) {
  const m = line.match(/^(?:\d+:\d+:)?(\S+) ([^\s(]+)(?:\((.*)\))?(?::\d+:\d+)? -> (\S+)$/);
  if (!m) continue;
  const [, type, name, params, off] = m;
  if (params === undefined) mojangField.set(`${cls}.${off}`, name);
  else mojangMethod.set(`${cls}.${off}(${params ? params.split(",").map(officialType).join("") : ""})${officialType(type)}`, name);
}

// The names the layer uses.
const used = new Set<string>(), bound = new Set<string>(); // `bound`: what the VM's own natives name (blood-jvm/pack_*.blood)
const vmFiles = ["pack_world.blood", "pack_shapes.blood", "launch.blood"].map((f) => join(ROOT, "blood-jvm", f));
for (const f of vmFiles) for (const m of readFileSync(f, "utf8").replaceAll("$$", "$").matchAll(/net\/minecraft\/class_\d+(?:\$class_\d+)*(?:\$\d+)?|\b(?:method|field|comp)_\d+\b/g)) { used.add(m[0]); bound.add(m[0]); }
// A class named without its package (`"class_2708 class_2661"`, joined with `net/minecraft/` where used) is the same class.
for (const f of readdirSync(LAYER)) if (/^mod_.*\.blood$/.test(f)) for (const m of readFileSync(join(LAYER, f), "utf8").matchAll(/(?<![\w\/$])class_\d+\b/g)) used.add(`net/minecraft/${m[0]}`);
for (const f of readdirSync(LAYER)) if (/^mod_.*\.blood$/.test(f) && f !== "mod_names.blood" && f !== "mod_api.blood" && f !== "mod_loader.blood") {
  for (const m of readFileSync(join(LAYER, f), "utf8").replaceAll("$$", "$").matchAll(/net\/minecraft\/class_\d+(?:\$class_\d+)*(?:\$\d+)?|\b(?:method|field|comp)_\d+\b/g)) used.add(m[0]);
}

const out: string[] = [], missing: string[] = [], official = (name: string) => classOfficial.get(name);
function mojangOf(inter: string): string | undefined {
  const o = official(inter);
  return o === undefined ? undefined : mojangClass.get(o);
}
const lines = new Map<string, string>();
for (const name of [...used].sort()) {
  if (name.startsWith("net/minecraft/")) {
    const whole = mojangOf(name);
    if (whole === undefined) missing.push(name); else lines.set(name, whole);
    continue;
  }
  const names = new Set<string>();
  for (const m of members) {
    if (m.inter !== name) continue;
    const hit = m.kind === "f" ? mojangField.get(`${m.cls}.${m.off}`) : mojangMethod.get(`${m.cls}.${m.off}${m.desc}`);
    if (hit) names.add(hit);
  }
  if (names.size === 1) lines.set(name, [...names][0]);
  else missing.push(`${name}${names.size ? ` (${[...names].join(" / ")})` : ""}`);
}
// A method the VM binds is found by its name and descriptor as the game has them: an override has its parent's intermediary
// name and is not listed in the tiny file, so the owner is not part of the key.
const mojangDesc = (official: string) => official.replace(/L([^;]+);/g, (_, c) => `L${mojangClass.get(c) ?? c};`);
const methodLines = new Map<string, string>();
for (const name of [...bound].sort()) if (name.startsWith("method_")) {
  for (const m of members) {
    if (m.inter !== name || m.kind !== "m") continue;
    const hit = mojangMethod.get(`${m.cls}.${m.off}${m.desc}`);
    if (!hit) continue;
    const key = `${hit} ${mojangDesc(m.desc)}`, was = methodLines.get(key);
    if (was !== undefined && was !== name) console.error(`game-names: ${key} is both ${was} and ${name}`);
    methodLines.set(key, name);
  }
}
for (const n of missing) console.error(`game-names: no single Mojang name for ${n}`);

const body = [...[...lines].map(([a, b]) => `${a} ${b}`), ...[...methodLines].map(([k, n]) => `M ${k} ${n}`)].join("\n").replaceAll("$", "$$$$");
const text = `/// The game's Fabric (intermediary) names the mod layer uses, each with its name under Mojang's own mappings, which a
/// NeoForge pack runs the game under. Written by \`bun tools/game-names.ts\` from the two real mapping files; one pair a line, and an M line (name, descriptor, intermediary name) for each method the VM binds.
namespace mc_proto

/// @derived none
pub const MOJANG_NAMES: str = """
${body}
"""
`;
if (args.includes("--check")) {
  if (!existsSync(OUT) || readFileSync(OUT, "utf8") !== text) { console.error("game-names: mod_names.blood is stale; run bun tools/game-names.ts"); process.exit(1); }
  console.log(`game-names: ${lines.size} names, ${missing.length} without a Mojang name`);
} else {
  writeFileSync(OUT, text);
  console.log(`game-names: ${lines.size} names written (${missing.length} without a Mojang name)`);
}
