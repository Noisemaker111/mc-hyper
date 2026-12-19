// Auto-generates deterministic Rust const tables (protocol packet IDs, block/item/entity registries,
// default block states) from a Minecraft server jar's official `--reports` JSONs, with SHA-256 provenance
// in the header. Zero hand-coded IDs: run it against the pinned server jar and the tables follow the game.
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import { which } from "./lib/machine.ts";

export type PacketRow = { phase: string; direction: string; id: number; name: string };
export type RegistryRow = { id: number; name: string };
export type DefaultBlockState = { name: string; id: number; properties?: [string, string][] };

export type ParsedLayouts = {
  version: string;
  packets: PacketRow[];
  blocks: RegistryRow[];
  items: RegistryRow[];
  entities: RegistryRow[];
  defaultBlockStates: DefaultBlockState[];
  blockStateCount: number;
  hashes: { blocks?: string; registries?: string; packets?: string };
};

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);
const sha256 = (text: string) => createHash("sha256").update(text).digest("hex");
const cmpStr = (a: string, b: string) => (a < b ? -1 : a > b ? 1 : 0);

function protocolIdOf(v: unknown): number | undefined {
  if (typeof v === "number" && Number.isFinite(v)) return v;
  if (isObj(v)) {
    if (typeof v.protocol_id === "number") return v.protocol_id;
    if (typeof v.id === "number") return v.id;
  }
  return undefined;
}

function parsePackets(raw: unknown, out: PacketRow[]): void {
  if (!isObj(raw)) return;
  for (const [key, value] of Object.entries(raw)) {
    const slash = key.indexOf("/");
    if (slash > 0 && isObj(value)) {
      // "<direction>/<phase>": { "<packet>": {"protocol_id": n} }
      const direction = key.slice(0, slash);
      const phase = key.slice(slash + 1).replace(/^[^:]+:/, "");
      for (const [name, entry] of Object.entries(value)) {
        const id = protocolIdOf(entry);
        if (id !== undefined) out.push({ phase, direction, id, name });
      }
    } else if (isObj(value) && ("clientbound" in value || "serverbound" in value)) {
      // "<phase>": { "<direction>": { "<packet>": ... } }
      const phase = key.replace(/^[^:]+:/, "");
      for (const direction of ["clientbound", "serverbound"]) {
        const byPacket = value[direction];
        if (!isObj(byPacket)) continue;
        for (const [name, entry] of Object.entries(byPacket)) {
          const id = protocolIdOf(entry);
          if (id !== undefined) out.push({ phase, direction, id, name });
        }
      }
    }
  }
}

function parseRegistry(raw: unknown): RegistryRow[] {
  const out: RegistryRow[] = [];
  if (!isObj(raw)) return out;
  const entries = isObj(raw.entries) ? raw.entries : raw;
  for (const [name, entry] of Object.entries(entries)) {
    if (name === "default") continue;
    const id = protocolIdOf(entry);
    if (id !== undefined) out.push({ id, name });
  }
  out.sort((a, b) => a.id - b.id || cmpStr(a.name, b.name));
  return out;
}

function parseBlocks(raw: unknown, defaults: DefaultBlockState[]): number {
  let total = 0;
  if (!isObj(raw)) return 0;
  for (const [name, entryRaw] of Object.entries(raw)) {
    if (!isObj(entryRaw)) continue;
    const entry = isObj(entryRaw.block) ? entryRaw.block : entryRaw;
    const states = entry.states;
    if (!Array.isArray(states)) continue;
    total += states.length;
    let selected: DefaultBlockState | undefined;
    for (const s of states) {
      if (!isObj(s) || typeof s.id !== "number") continue;
      if (selected && s.default !== true) continue;
      selected = { name, id: s.id };
      if (isObj(s.properties)) {
        selected.properties = Object.entries(s.properties)
          .map(([key, value]): [string, string] => [key, String(value)])
          .sort(([a], [b]) => cmpStr(a, b));
      }
    }
    if (selected) defaults.push(selected);
  }
  return total;
}

/** Parses the three official `--reports` JSON texts (each optional) into sorted layout tables. */
export function parseReports(inputs: { blocksJson?: string; registriesJson?: string; packetsJson?: string; version?: string }): ParsedLayouts {
  const hashes: ParsedLayouts["hashes"] = {};
  const packets: PacketRow[] = [];
  if (inputs.packetsJson !== undefined) {
    hashes.packets = sha256(inputs.packetsJson);
    parsePackets(JSON.parse(inputs.packetsJson), packets);
  }
  packets.sort((a, b) => cmpStr(a.phase, b.phase) || cmpStr(a.direction, b.direction) || a.id - b.id || cmpStr(a.name, b.name));

  let blocks: RegistryRow[] = [];
  let items: RegistryRow[] = [];
  let entities: RegistryRow[] = [];
  if (inputs.registriesJson !== undefined) {
    hashes.registries = sha256(inputs.registriesJson);
    const regs = JSON.parse(inputs.registriesJson) as unknown;
    if (isObj(regs)) {
      for (const [key, value] of Object.entries(regs)) {
        const short = key.includes(":") ? key.slice(key.indexOf(":") + 1) : key;
        if (short === "block") blocks = parseRegistry(value);
        else if (short === "item") items = parseRegistry(value);
        else if (short === "entity_type" || short === "entity") entities = parseRegistry(value);
      }
    }
  }

  const defaultBlockStates: DefaultBlockState[] = [];
  let blockStateCount = 0;
  if (inputs.blocksJson !== undefined) {
    hashes.blocks = sha256(inputs.blocksJson);
    blockStateCount = parseBlocks(JSON.parse(inputs.blocksJson), defaultBlockStates);
  }
  defaultBlockStates.sort((a, b) => cmpStr(a.name, b.name));

  return {
    version: inputs.version?.trim() ? inputs.version : "unknown",
    packets,
    blocks,
    items,
    entities,
    defaultBlockStates,
    blockStateCount,
    hashes,
  };
}

const rsStr = (s: string) =>
  `"${s.replace(/\\/g, "\\\\").replace(/"/g, '\\"').replace(/[\u0000-\u001f]/g, (c) => `\\u{${c.charCodeAt(0).toString(16)}}`)}"`;

/** One tuple row. rustfmt wraps multi-row table entries past 67 columns (verified against rustfmt 1.10:
 * rows of 67 stay inline, rows of 68+ break one field per line), so mirror that threshold here. */
function tupleRow(parts: string[], multiRow: boolean): string[] {
  const one = `    (${parts.join(", ")}),`;
  if (!multiRow || one.length <= 67) return [one];
  return ["    (", ...parts.map((part) => `        ${part},`), "    ),"];
}

/** Renders parsed layouts as deterministic, rustfmt-shaped Rust source. */
export function renderLayoutsRs(p: ParsedLayouts): string {
  const hashLine = (label: string, h?: string) => `// ${label} sha256: ${h ?? "absent"}`;
  const lines: string[] = [
    "// AUTO-GENERATED by tools/gen-layouts.ts — DO NOT HAND-EDIT",
    `// source version: ${p.version}`,
    hashLine("blocks.json", p.hashes.blocks),
    hashLine("registries.json", p.hashes.registries),
    hashLine("packets.json", p.hashes.packets),
    "",
  ];
  if (p.packets.length === 0) {
    lines.push("pub const PROTOCOL_PACKETS: &[(&str, &str, i32, &str)] = &[];", "");
  } else {
    lines.push("pub const PROTOCOL_PACKETS: &[(&str, &str, i32, &str)] = &[");
    for (const r of p.packets) lines.push(...tupleRow([rsStr(r.phase), rsStr(r.direction), String(r.id), rsStr(r.name)], p.packets.length > 1));
    lines.push("];", "");
  }
  const registry = (name: string, rows: RegistryRow[]) => {
    if (rows.length === 0) { lines.push(`pub const ${name}: &[(i32, &str)] = &[];`, ""); return; }
    lines.push(`pub const ${name}: &[(i32, &str)] = &[`);
    for (const r of rows) lines.push(...tupleRow([String(r.id), rsStr(r.name)], rows.length > 1));
    lines.push("];", "");
  };
  registry("BLOCK_REGISTRY", p.blocks);
  registry("ITEM_REGISTRY", p.items);
  registry("ENTITY_REGISTRY", p.entities);
  lines.push(`pub const BLOCK_STATE_COUNT: usize = ${p.blockStateCount};`, "");
  if (p.defaultBlockStates.length === 0) {
    lines.push("pub const DEFAULT_BLOCK_STATES: &[(&str, u32)] = &[];");
  } else {
    lines.push("pub const DEFAULT_BLOCK_STATES: &[(&str, u32)] = &[");
    for (const r of p.defaultBlockStates) lines.push(...tupleRow([rsStr(r.name), String(r.id)], p.defaultBlockStates.length > 1));
    lines.push("];");
  }
  // Many blocks share the same default property set. Emit each set once.
  const propertyGroups = new Map<string, number[]>();
  for (const { id, properties } of p.defaultBlockStates) {
    if (!properties?.length) continue;
    const row = properties.map(([key, value]) => `(${rsStr(key)}, ${rsStr(value)})`).join(", ");
    const ids = propertyGroups.get(row) ?? [];
    ids.push(id);
    propertyGroups.set(row, ids);
  }
  lines.push(
    "",
    "/// Properties of vanilla default states, as stored in the Anvil palette.",
    "#[rustfmt::skip]",
    "pub fn default_state_properties(state_id: i32) -> &'static [(&'static str, &'static str)] {",
    "    match state_id {",
    ...Array.from(propertyGroups, ([row, ids]) => `        ${ids.sort((a, b) => a - b).join(" | ")} => &[${row}],`),
    "        _ => &[],",
    "    }",
    "}",
    "",
    "pub fn packet_id(phase: &str, direction: &str, name: &str) -> Option<i32> {",
    "    PROTOCOL_PACKETS",
    "        .iter()",
    "        .find(|&&(p, d, _, n)| p == phase && d == direction && n == name)",
    "        .map(|&(_, _, id, _)| id)",
    "}",
    "",
    "pub fn block_name_by_id(id: i32) -> Option<&'static str> {",
    "    BLOCK_REGISTRY",
    "        .iter()",
    "        .find(|&&(block_id, _)| block_id == id)",
    "        .map(|&(_, name)| name)",
    "}",
    "",
  );
  return lines.join("\n");
}

function readIfExists(path: string): string | undefined {
  return existsSync(path) ? readFileSync(path, "utf8") : undefined;
}

function versionFromJarName(jar: string): string {
  const m = basename(jar).match(/(\d+\.\d+(?:\.\d+)?)/);
  return m ? m[1] : "unknown";
}

const usage = "usage: bun tools/gen-layouts.ts --reports <dir> --out <file.rs> [--version <mc-ver>] [--json]\n" +
  "       bun tools/gen-layouts.ts --server-jar <server.jar> --out <file.rs> [--work-dir .runs/reports] [--version <mc-ver>] [--json]";

function main(): void {
  const args = process.argv.slice(2);
  const valueFlags = ["--reports", "--out", "--version", "--server-jar", "--work-dir"];
  const vals = new Map<string, string>();
  let asJson = false;
  for (let i = 0; i < args.length; i++) {
    const a = args[i];
    if (a === "--json") { asJson = true; continue; }
    if (a === "-h" || a === "--help") { console.log(usage); return; }
    if (valueFlags.includes(a)) {
      const v = args[++i];
      if (v === undefined) { console.error(usage); process.exit(2); }
      vals.set(a, v);
      continue;
    }
    console.error(`unknown flag: ${a}\n${usage}`);
    process.exit(2);
  }
  const out = vals.get("--out");
  const reportsDir = vals.get("--reports");
  const serverJar = vals.get("--server-jar");
  if (!out || (reportsDir !== undefined && serverJar !== undefined) || (reportsDir === undefined && serverJar === undefined)) {
    console.error(usage);
    process.exit(2);
  }
  let version = vals.get("--version");
  let blocksJson: string | undefined;
  let registriesJson: string | undefined;
  let packetsJson: string | undefined;

  if (serverJar !== undefined) {
    if (!existsSync(serverJar)) { console.error(`not found: ${serverJar}`); process.exit(1); }
    const workDir = vals.get("--work-dir") ?? ".runs/reports";
    const java = which("java");
    if (!java) { console.error("java not found on PATH (needed to run the server jar's --reports)"); process.exit(1); }
    mkdirSync(workDir, { recursive: true });
    const run = Bun.spawnSync(
      [java, "-DbundlerMainClass=net.minecraft.data.Main", "-jar", serverJar, "--reports", "--output", workDir],
      { stdout: "pipe", stderr: "pipe" },
    );
    if (run.exitCode !== 0) {
      console.error(`--reports failed (exit ${run.exitCode}):\n${new TextDecoder().decode(run.stderr).slice(0, 1500)}`);
      process.exit(1);
    }
    const reportsPath = join(workDir, "reports");
    blocksJson = readIfExists(join(reportsPath, "blocks.json"));
    registriesJson = readIfExists(join(reportsPath, "registries.json"));
    packetsJson = readIfExists(join(reportsPath, "packets.json"));
    for (const [label, text] of [["blocks.json", blocksJson], ["registries.json", registriesJson], ["packets.json", packetsJson]] as const)
      if (text === undefined) console.error(`warning: missing ${label} in ${reportsPath}`);
    version ??= versionFromJarName(serverJar);
  } else {
    // --reports <dir>: the JSONs live directly in <dir>, or under <dir>/reports when given the parent.
    let base = reportsDir!;
    if (readIfExists(join(base, "blocks.json")) === undefined && readIfExists(join(base, "registries.json")) === undefined && readIfExists(join(base, "packets.json")) === undefined && existsSync(join(base, "reports")))
      base = join(base, "reports");
    blocksJson = readIfExists(join(base, "blocks.json"));
    registriesJson = readIfExists(join(base, "registries.json"));
    packetsJson = readIfExists(join(base, "packets.json"));
    for (const [label, text] of [["blocks.json", blocksJson], ["registries.json", registriesJson], ["packets.json", packetsJson]] as const)
      if (text === undefined) console.error(`warning: missing ${label} in ${base}`);
  }

  if (blocksJson === undefined && registriesJson === undefined && packetsJson === undefined) {
    console.error("warning: no blocks.json, registries.json or packets.json found; nothing to generate");
    process.exit(1);
  }

  let parsed: ParsedLayouts;
  try {
    parsed = parseReports({ blocksJson, registriesJson, packetsJson, version });
  } catch (e) {
    console.error(`failed to parse reports: ${(e as Error).message}`);
    process.exit(1);
  }
  mkdirSync(dirname(out) || ".", { recursive: true });
  writeFileSync(out, renderLayoutsRs(parsed));
  const counts = {
    out,
    version: parsed.version,
    packets: parsed.packets.length,
    blocks: parsed.blocks.length,
    items: parsed.items.length,
    entities: parsed.entities.length,
    defaultBlockStates: parsed.defaultBlockStates.length,
    blockStateCount: parsed.blockStateCount,
    hashes: parsed.hashes,
  };
  if (asJson) console.log(JSON.stringify(counts));
  else console.log(`generated ${out}: packets=${counts.packets} blocks=${counts.blocks} items=${counts.items} entities=${counts.entities} defaultBlockStates=${counts.defaultBlockStates} blockStateCount=${counts.blockStateCount} version=${counts.version}`);
}

if (import.meta.main) main();
