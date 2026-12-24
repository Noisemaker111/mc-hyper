// Generates ../tables/*.blood from PrismarineJS/minecraft-data (MIT). Run: bun install && bun generate.ts
// Output is data only: packet schemas, registry id maps, registry codecs, legacy (1.12.2) maps.
import { writeFileSync } from "node:fs";
import { createRequire } from "node:module";
const require = createRequire(import.meta.url);
const mcData = require("minecraft-data");
const legacy = require("minecraft-data/minecraft-data/data/pc/common/legacy.json");

const SERVER = "1.21.1";
const CLIENTS = ["1.12.2", "1.20.1", "1.21.1", "1.21.4"];
const data: Record<string, any> = Object.fromEntries(CLIENTS.map((v) => [v, mcData(v)]));
const proto = (v: string) => data[v].version.version as number;

// ---- packet schema -> compact token stream ----------------------------------
const PRIM: Record<string, string> = {
  varint: "vi", varlong: "vl", u8: "u8", i8: "i8", u16: "u16", i16: "i16", u32: "u32", i32: "i32",
  u64: "u64", i64: "i64", f32: "f32", f64: "f64", bool: "b", UUID: "uuid", void: "v",
  restBuffer: "rest", nbt: "nbt", optionalNbt: "onbt", anonymousNbt: "anbt", anonOptionalNbt: "aonbt",
};
const tok = (s: unknown) => {
  const t = String(s);
  if (t === "" || /\s/.test(t)) throw new Error("bad token " + JSON.stringify(s));
  return t;
};

function emitSchema(v: string) {
  const p = data[v].protocol;
  const named: string[] = [];
  const index = new Map<string, number>();
  // A named type is resolved in the scope of its direction, falling back to the global types.
  const ref = (name: string, scope: any, scopeKey: string, params: Record<string, string>): number => {
    const local = scope?.[name] !== undefined;
    const def = local ? scope[name] : p.types[name];
    if (def === undefined) throw new Error(`${v}: unknown type ${name}`);
    const key = (local ? scopeKey : "") + ":" + name + JSON.stringify(params);
    const hit = index.get(key);
    if (hit !== undefined) return hit;
    const i = named.length;
    named.push("");
    index.set(key, i);
    named[i] = `${tok(name)} ${node(def, scope, scopeKey, params)}`;
    return i;
  };
  const node = (t: any, scope: any, sk: string, params: Record<string, string>): string => {
    if (typeof t === "string") {
      if (PRIM[t]) return PRIM[t];
      if (t === "string") return "str";
      if (t === "pstring") return "str";
      return `ref ${ref(t, scope, sk, params)}`;
    }
    const [k, o] = t;
    const rec = (x: any) => node(x, scope, sk, params);
    const count = (o: any) =>
      o.countType ? `c ${rec(o.countType)}` : typeof o.count === "number" ? `n ${o.count}` : `f ${tok(o.count)}`;
    switch (k) {
      case "container":
        return `con ${o.length} ${o.map((f: any) => `${tok(f.anon ? "_" : f.name)} ${rec(f.type)}`).join(" ")}`;
      case "switch": {
        let cmp = o.compareTo;
        if (cmp === "$compareTo") cmp = params["compareTo"];
        const cases = Object.entries(o.fields);
        return `sw ${tok(cmp)} ${cases.length} ${cases.map(([key, x]) => `${tok(key)} ${rec(x)}`).join(" ")} ${o.default ? rec(o.default) : "v"}`;
      }
      case "array": return `arr ${count(o)} ${rec(o.type)}`;
      case "buffer": return `buf ${count(o)}`;
      case "pstring": return "str";
      case "option": return `opt ${rec(o)}`;
      case "bitfield": return `bf ${o.length} ${o.map((f: any) => `${tok(f.name)} ${f.size} ${f.signed ? 1 : 0}`).join(" ")}`;
      case "bitflags": {
        const flags = Array.isArray(o.flags) ? o.flags : Object.entries(o.flags).sort((a: any, b: any) => a[1] - b[1]).map((e) => e[0]);
        return `flg ${rec(o.type)} ${flags.length} ${flags.map((f: string) => tok(f || "_")).join(" ")}`;
      }
      case "mapper": {
        const m = Object.entries(o.mappings);
        return `map ${rec(o.type)} ${m.length} ${m.map(([key, val]) => `${Number(key)} ${tok(val)}`).join(" ")}`;
      }
      case "entityMetadataLoop": return `eml ${o.endVal} ${rec(o.type)}`;
      case "topBitSetTerminatedArray": return `top ${rec(o.type)}`;
      case "registryEntryHolder":
        return `reh ${tok(o.baseName)} ${tok(o.otherwise.name)} ${rec(o.otherwise.type)}`;
      case "registryEntryHolderSet":
        return `rehs ${tok(o.base.name)} ${rec(o.base.type)} ${tok(o.otherwise.name)} ${rec(o.otherwise.type)}`;
      default:
        // Parameterized named type, e.g. ["particleData", {compareTo: "particleId"}].
        return `ref ${ref(k, scope, sk, o ?? {})}`;
    }
  };
  const lines: string[] = [];
  for (const state of ["handshaking", "status", "login", "configuration", "play"]) {
    for (const dir of ["toClient", "toServer"]) {
      const scope = p[state]?.[dir]?.types;
      if (!scope?.packet) continue;
      const [nameMapper, paramSwitch] = scope.packet[1];
      const mappings = nameMapper.type[1].mappings;
      for (const [id, name] of Object.entries(mappings)) {
        const typeName = paramSwitch.type[1].fields[name as string];
        const schema = typeName === "void" || typeName === undefined ? "v" : node(typeName, scope, `${state}.${dir}`, {});
        lines.push(`P ${state} ${dir === "toClient" ? "c" : "s"} ${Number(id)} ${tok(name)} ${schema}`);
      }
    }
  }
  return named.map((n, i) => `T ${i} ${n}`).concat(lines).map((l) => l.trimEnd());
}

// ---- registry maps ------------------------------------------------------------
function rle(values: number[]): string {
  // runs of (count, first) where each following value is first + k (identity-like runs) or constant.
  const out: string[] = [];
  let i = 0;
  while (i < values.length) {
    let inc = 1;
    while (i + inc < values.length && values[i + inc] === values[i] + inc) inc++;
    let same = 1;
    while (i + same < values.length && values[i + same] === values[i]) same++;
    if (inc >= same) { out.push(`${inc} ${values[i]} 1`); i += inc; }
    else { out.push(`${same} ${values[i]} 0`); i += same; }
  }
  return out.join(" ");
}

// Newer block/item names that older games lack, rewritten until a name exists.
const STAND_IN: [RegExp, string][] = [
  [/^waxed_/, ""],
  [/^(exposed|weathered|oxidized)_/, ""],
  [/copper_bulb|copper_grate|chiseled_copper|cut_copper|copper_block|^copper_(ore|door|trapdoor)$/, "@copper"],
  [/^raw_copper_block$/, "@copper"],
  [/^crafter$/, "dropper"],
  [/pale_oak|cherry|mangrove|bamboo|crimson|warped/, "@wood"],
  [/^polished_tuff|^tuff_brick|^chiseled_tuff/, "stone_bricks"],
  [/^tuff/, "andesite"],
  [/deepslate.*_ore$/, "@deepslate_ore"],
  [/deepslate|blackstone|basalt/, "cobblestone"],
  [/^wind_charge$/, "snowball"],
  [/^mace$/, "iron_axe"],
  [/^breeze_rod$/, "blaze_rod"],
  [/spawn_egg$/, "egg"],
];
const WOODS = /pale_oak|cherry|mangrove|bamboo|crimson|warped/;
function standInName(name: string, has: (n: string) => boolean): string | undefined {
  let n = name;
  for (let pass = 0; pass < 4; pass++) {
    if (has(n)) return n;
    for (const [re, to] of STAND_IN) {
      if (!re.test(n)) continue;
      if (to === "@copper") n = has("copper_block") ? "copper_block" : "orange_terracotta";
      else if (to === "@wood") n = n.replace(WOODS, "oak").replace("oak_stem", "oak_log").replace("oak_hyphae", "oak_wood").replace("oak_nylium", "grass_block");
      else if (to === "@deepslate_ore") n = n.replace("deepslate_", "");
      else n = n.replace(re, to);
      break;
    }
  }
  return has(n) ? n : undefined;
}

// State id for a block's properties: mixed radix in declaration order, last property fastest.
const propValues = (p: any): string[] =>
  p.values ? p.values.map(String) : p.type === "bool" ? ["true", "false"] : [...Array(p.num_values).keys()].map(String);
function stateProps(block: any, offset: number): Record<string, string> {
  const out: Record<string, string> = {};
  let rest = offset;
  for (let i = (block.states?.length ?? 0) - 1; i >= 0; i--) {
    const p = block.states[i];
    const vals = propValues(p);
    out[p.name] = vals[rest % vals.length];
    rest = Math.floor(rest / vals.length);
  }
  return out;
}
function stateId(block: any, props: Record<string, string>): number {
  const def = stateProps(block, block.defaultState - block.minStateId);
  let id = 0;
  for (const p of block.states ?? []) {
    const vals = propValues(p);
    let at = vals.indexOf(props[p.name]);
    if (at < 0) at = vals.indexOf(def[p.name]);
    id = id * vals.length + at;
  }
  return block.minStateId + id;
}
const emptyShape = (d: any, name: string) => d.blockCollisionShapes?.blocks?.[name] === 0;

function blockMap(to: string): number[] {
  const src = data[SERVER], dst = data[to];
  const out: number[] = [];
  for (const b of src.blocksArray) {
    const target = standInName(b.name, (n) => !!dst.blocksByName[n]);
    for (let s = b.minStateId; s <= b.maxStateId; s++) {
      if (target) out[s] = stateId(dst.blocksByName[target], stateProps(b, s - b.minStateId));
      else out[s] = dst.blocksByName[emptyShape(src, b.name) ? "air" : "stone"].defaultState;
    }
  }
  return out;
}

// ---- 1.12.2: flattened 1.21.1 names -> (id << 4 | meta) ------------------------
const RENAMES_112: Record<string, string> = {
  short_grass: "grass", dirt_path: "grass_path", oak_sign: "sign", oak_wall_sign: "wall_sign",
  oak_door: "oak_door", nether_bricks: "nether_bricks", snow: "snow", snow_block: "snow_block",
};
const parseState = (s: string) => {
  const m = /^minecraft:([a-z0-9_]+)(?:\[(.*)\])?$/.exec(s)!;
  return { name: m[1], props: Object.fromEntries((m[2] ?? "").split(",").filter(Boolean).map((kv) => kv.split("="))) as Record<string, string> };
};
function legacyBlocks(): Map<string, { key: number; props: Record<string, string> }[]> {
  const byName = new Map<string, { key: number; props: Record<string, string> }[]>();
  for (const [k, v] of Object.entries(legacy.blocks as Record<string, string>)) {
    const [id, meta] = k.split(":").map(Number);
    const st = parseState(v);
    if (!byName.has(st.name)) byName.set(st.name, []);
    byName.get(st.name)!.push({ key: id * 16 + meta, props: st.props });
  }
  return byName;
}
const COPPER_112 = 159 * 16 + 1; // orange stained terracotta
function blockMap112(): number[] {
  const src = data[SERVER];
  const table = legacyBlocks();
  const find = (n: string) => table.get(n) ?? table.get(RENAMES_112[n] ?? "");
  const out: number[] = [];
  for (const b of src.blocksArray) {
    let entries = find(b.name);
    let fixed: number | undefined;
    if (!entries) {
      if (/copper/.test(b.name) && !/ore|door|trapdoor|raw/.test(b.name)) fixed = COPPER_112;
      else if (b.name === "crafter") fixed = 158 * 16; // dropper
      else {
        const n = standInName(b.name, (x) => !!find(x));
        if (n) entries = find(n);
        else fixed = emptyShape(src, b.name) || /air$/.test(b.name) ? 0 : 1 * 16;
      }
    }
    for (let s = b.minStateId; s <= b.maxStateId; s++) {
      if (fixed !== undefined) { out[s] = fixed; continue; }
      const props = stateProps(b, s - b.minStateId);
      let best = entries![0], score = -1;
      for (const e of entries!) {
        const sc = Object.entries(e.props).reduce((n, [k, v]) => n + (props[k] === v ? 1 : -1), 0);
        if (sc > score) { best = e; score = sc; }
      }
      out[s] = best.key;
    }
  }
  return out;
}

// ---- name-matched id maps ------------------------------------------------------
function nameMap(src: any[], dst: any[], fallback: (name: string, has: (n: string) => boolean) => string | undefined, missing: number): number[] {
  const byName = new Map(dst.map((e: any) => [e.name, e.id]));
  const out: number[] = [];
  const max = Math.max(...src.map((e: any) => e.id));
  for (let i = 0; i <= max; i++) out[i] = missing;
  for (const e of src) {
    const n = fallback(e.name, (x) => byName.has(x));
    out[e.id] = n === undefined ? missing : byName.get(n)!;
  }
  return out;
}
const same = (n: string, has: (n: string) => boolean) => (has(n) ? n : undefined);
const registry = (v: string, kind: string): any[] => {
  const d = data[v];
  if (kind === "item") return d.itemsArray;
  if (kind === "entity") return d.entitiesArray;
  if (kind === "particle") return d.particlesArray ?? Object.values(d.particles ?? {});
  if (kind === "sound") return d.soundsArray ?? Object.values(d.sounds ?? {});
  return [];
};

// 1.12.2 items: (id << 16 | damage). Items the game lacks become a numbered unbreakable diamond hoe
// that the generated resource pack retextures; `custom` lists them.
const DIAMOND_HOE = 293;
const PLAIN_112: Record<string, string> = { snowball: "snowball", short_grass: "tallgrass", clock: "clock", oak_sign: "sign" };
function items112() {
  const src = data[SERVER];
  const byFlat = new Map<string, number>();
  for (const [k, v] of Object.entries(legacy.items as Record<string, string>)) {
    const [id, meta] = k.split(":").map(Number);
    const st = parseState(v);
    if (!byFlat.has(st.name)) byFlat.set(st.name, id * 65536 + meta);
  }
  const old = data["1.12.2"];
  for (const e of old.itemsArray) if (!byFlat.has(e.name)) byFlat.set(e.name, e.id * 65536);
  for (const [n, o] of Object.entries(PLAIN_112)) if (old.itemsByName[o]) byFlat.set(n, old.itemsByName[o].id * 65536);
  const out: number[] = [];
  const custom: { id: number; name: string; display: string; damage: number; block: boolean }[] = [];
  for (const e of src.itemsArray) {
    const hit = byFlat.get(e.name);
    if (hit !== undefined) { out[e.id] = hit; continue; }
    const damage = custom.length + 1;
    custom.push({ id: e.id, name: e.name, display: e.displayName, damage, block: !!src.blocksByName[e.name] });
    out[e.id] = DIAMOND_HOE * 65536 + damage;
  }
  for (let i = 0; i < out.length; i++) out[i] ??= 0;
  if (custom.length > 1500) throw new Error("diamond hoe damage range exhausted");
  return { out, custom };
}

// Items newer than `to`: CustomModelData on a stand-in base item.
function customItems(to: string) {
  const src = data[SERVER], dst = data[to];
  const out: { id: number; name: string; display: string; base: string; cmd: number; block: boolean }[] = [];
  for (const e of src.itemsArray) {
    if (dst.itemsByName[e.name]) continue;
    const base = standInName(e.name, (n) => !!dst.itemsByName[n]) ?? "paper";
    out.push({ id: e.id, name: e.name, display: e.displayName, base, cmd: 7300 + out.length, block: !!src.blocksByName[e.name] });
  }
  return out;
}

// ---- emit ---------------------------------------------------------------------
const chunks = (s: string) => {
  // Keep individual string literals small for the compiler.
  const lines = s.split("\n");
  const out: string[] = [];
  let cur = "";
  for (const l of lines) {
    if (cur.length + l.length > 30000 && cur) { out.push(cur); cur = ""; }
    cur += l + "\n";
  }
  if (cur) out.push(cur);
  return out;
};
function emitFile(file: string, fn: string, text: string) {
  if (text.includes('"#')) throw new Error("raw string terminator in data");
  const parts = chunks(text);
  const body = parts.map((p, i) => `priv fn ${fn}_part${i}(mut out: str) {\n    out.push(r#"${p}"#)\n}`).join("\n\n");
  writeFileSync(new URL(`../tables/${file}.blood`, import.meta.url),
    `// GENERATED by gen/generate.ts from PrismarineJS/minecraft-data ${require("minecraft-data/package.json").version} (MIT). Do not edit.\nnamespace refract\n\n${body}\n\npub fn ${fn}() -> str {\n    let out = ""\n${parts.map((_, i) => `    ${fn}_part${i}(mut out)`).join("\n")}\n    out\n}\n`);
}

const wrapWords = (prefix: string, words: string) => {
  const w = words.split(" ");
  const out: string[] = [];
  for (let i = 0; i < w.length; i += 600) out.push(`${prefix} ${w.slice(i, i + 600).join(" ")}`);
  return out;
};

const server = data[SERVER];
for (const v of CLIENTS) {
  const p = proto(v);
  emitFile(`schema_${p}`, `schema_${p}`, emitSchema(v).join("\n"));
}

for (const v of CLIENTS) {
  if (v === SERVER) continue;
  const p = proto(v), dst = data[v];
  const lines: string[] = [];
  if (v === "1.12.2") {
    lines.push(...wrapWords("B", rle(blockMap112())));
    const { out, custom } = items112();
    lines.push(...wrapWords("I", rle(out)));
    for (const c of custom) lines.push(`C ${c.id} ${c.name} ${DIAMOND_HOE} ${c.damage} ${c.block ? 1 : 0} ${c.display}`);
    // Mobs keep their 1.12 numeric ids; names that changed since are bridged.
    const alias: Record<string, string> = { evoker: "evocation_illager", vindicator: "vindication_illager", iron_golem: "villager_golem", snow_golem: "snowman", zombified_piglin: "zombie_pigman", end_crystal: "ender_crystal" };
    const mobs = new Map(dst.entitiesArray.filter((e: any) => e.type === "mob").map((e: any) => [e.name, e.internalId ?? e.id]));
    const ent: number[] = [];
    for (const e of server.entitiesArray) ent[e.id] = (mobs.get(alias[e.name] ?? e.name) as number) ?? 0;
    for (let i = 0; i < ent.length; i++) ent[i] ??= 0;
    lines.push(...wrapWords("E", rle(ent)));
  } else {
    lines.push(...wrapWords("B", rle(blockMap(v))));
    const custom = customItems(v);
    const items = nameMap(server.itemsArray, dst.itemsArray, (n, has) => standInName(n, has) ?? "paper", 0);
    lines.push(...wrapWords("I", rle(items)));
    for (const c of custom) lines.push(`C ${c.id} ${c.name} ${dst.itemsByName[c.base].id} ${c.cmd} ${c.block ? 1 : 0} ${c.display}`);
    lines.push(...wrapWords("E", rle(nameMap(server.entitiesArray, dst.entitiesArray, (n, has) => standInName(n, has) ?? (n === "bogged" ? "skeleton" : n === "breeze" ? "blaze" : "armor_stand"), 0))));
    // Block registry ids (tags name blocks, not states).
    lines.push(...wrapWords("K", rle(nameMap(server.blocksArray, dst.blocksArray, (n, has) => standInName(n, has), 0))));
    // Serverbound items map back by name.
    lines.push(...wrapWords("R", rle(nameMap(dst.itemsArray, server.itemsArray, same, 0))));
    const codec = dst.loginPacket?.dimensionCodec ?? mcData("1.21.3").loginPacket.dimensionCodec;
    lines.push("J " + JSON.stringify(codec).replaceAll(`"#`, `"\\u0023`));
  }
  lines.push(...wrapWords("Q", rle(nameMap(registry(SERVER, "sound"), registry(v, "sound"), same, -1))));
  emitFile(`maps_${p}`, `maps_${p}`, lines.join("\n"));
}

// Server-side names, for resource-pack and window titles.
emitFile("names_767", "names_767",
  [...server.itemsArray.map((e: any) => `I ${e.id} ${e.name} ${e.displayName}`),
   ...server.entitiesArray.map((e: any) => `E ${e.id} ${e.name}`),
   ...server.biomesArray.map((e: any) => `O ${e.id} ${e.name}`)].join("\n"));
console.log("tables written");
