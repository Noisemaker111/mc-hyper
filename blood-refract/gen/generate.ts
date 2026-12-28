// Generates ../tables/*.blood from PrismarineJS/minecraft-data (MIT). Run: bun install && bun generate.ts
// Output is data only: packet schemas, registry id maps, registry codecs, legacy (1.12.2) maps.
import { readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { availableParallelism } from "node:os";
import { join } from "node:path";
import { reportBlocks, reportedBlocks, reportHas, reportNames, reportRegistries, soundFiles, stock, type Stock } from "./stock";
import { playTags, writeConfig } from "./vanilla-tags";
const require = createRequire(import.meta.url);
const mcData = require("minecraft-data");
const legacy = require("minecraft-data/minecraft-data/data/pc/common/legacy.json");

const SERVER = "1.21.1";
// Every connectable version, oldest first: adding one here generates its tables. `pack` is its
// resource-pack format, for the items it lacks. `as` names the version whose blocks an otherwise
// separate protocol shares. `proto` overrides a number minecraft-data has wrong. `also` lists
// releases that speak this one's protocol (or, under another number, its exact wire format).
const VERSIONS: { name: string; pack: number; as?: string; proto?: number; also?: Record<string, number> }[] = [
  { name: "1.8.9", pack: 1 },
  { name: "1.9", pack: 2, as: "1.9.4" },
  { name: "1.9.2", pack: 2, as: "1.9.4", also: { "1.9.1": 108 } },
  { name: "1.9.4", pack: 2 },
  { name: "1.10.2", pack: 2 },
  { name: "1.11", pack: 3, as: "1.11.2" },
  { name: "1.11.2", pack: 3 },
  { name: "1.12", pack: 3 },
  { name: "1.12.1", pack: 3 },
  { name: "1.12.2", pack: 3 },
  { name: "1.13", pack: 4, as: "1.13.1" },
  { name: "1.13.1", pack: 4 },
  { name: "1.13.2", pack: 4 },
  { name: "1.14", pack: 4, as: "1.14.4" },
  { name: "1.14.1", pack: 4, as: "1.14.4", also: { "1.14.2": 485 } },
  { name: "1.14.3", pack: 4, as: "1.14.4" },
  { name: "1.14.4", pack: 4 },
  { name: "1.15", pack: 5, as: "1.15.2" },
  { name: "1.15.1", pack: 5, as: "1.15.2" },
  { name: "1.15.2", pack: 5 },
  { name: "1.16", pack: 5, as: "1.16.1" },
  { name: "1.16.1", pack: 5 },
  { name: "1.16.2", pack: 6, as: "1.16.5" },
  { name: "1.16.3", pack: 6, as: "1.16.5" },
  { name: "1.16.5", pack: 6 },
  { name: "1.17", pack: 7, as: "1.18.2" },
  { name: "1.17.1", pack: 7, as: "1.18.2" },
  { name: "1.18.1", pack: 8, as: "1.18.2" },
  { name: "1.18.2", pack: 8 },
  { name: "1.19", pack: 9, as: "1.19.2" },
  { name: "1.19.2", pack: 9, also: { "1.19.1": 760 } },
  { name: "1.19.3", pack: 12 },
  { name: "1.19.4", pack: 13 },
  { name: "1.20.1", pack: 15 },
  { name: "1.20.2", pack: 18 },
  { name: "1.20.4", pack: 22 },
  { name: "1.20.6", pack: 32 },
  { name: "1.21.1", pack: 34 },
  { name: "1.21.3", pack: 42 },
  { name: "1.21.4", pack: 46 },
  { name: "1.21.5", pack: 55 },
  { name: "1.21.6", pack: 63 },
  { name: "1.21.8", pack: 64, also: { "1.21.7": 772 } },
  { name: "1.21.9", pack: 69, also: { "1.21.10": 773 } },
  { name: "1.21.11", pack: 75 },
  { name: "26.1", pack: 84, also: { "26.1.1": 775, "26.1.2": 775 } },
  { name: "26.2", pack: 88 },
  { name: "26.3", pack: 97 },
  { name: "26.4", pack: 104 },
  { name: "26.4.1", pack: 104, as: "26.4" },
];
const CLIENTS = VERSIONS.map((v) => v.name);
// Versions from before the flattening address blocks and items by numeric id and metadata.
const NUMERIC = ["1.8.9", "1.9", "1.9.2", "1.9.4", "1.10.2", "1.11", "1.11.2", "1.12", "1.12.1", "1.12.2"];
// Block compatibility checkpoints need no packet codec. Compose the numeric edges once at
// generation time, so translating a chunk does one lookup per palette entry.
const CHECKPOINTS = ["1.8.9", "1.9.4", "1.11.2", "1.12.2", "1.13.1", "1.13.2", "1.14.4", "1.15.2", "1.16.1", "1.16.5", "1.18.2", "1.19.2", "1.19.3", "1.19.4", "1.20.1", "1.20.2", "1.20.4", "1.20.6", "1.21.1", "1.21.3", "1.21.4", "1.21.5", "1.21.6", "1.21.8", "1.21.9", "1.21.11", "26.1", "26.2", "26.3", "26.4"];
// minecraft-data has not released these (drafts.ts); their blocks are read from Mojang's report.
const DRAFTED = ["26.2", "26.3", "26.4", "26.4.1"];
const data: Record<string, any> = Object.fromEntries([...new Set([...CHECKPOINTS, ...CLIENTS])].map((v) => [v, mcData(v)]));
function route(from: string, to: string) {
  const a = CHECKPOINTS.indexOf(from), b = CHECKPOINTS.indexOf(to);
  if (a < 0 || b < 0) throw new Error(`Unknown registry checkpoint: ${from} -> ${to}`);
  return a <= b ? CHECKPOINTS.slice(a, b + 1) : CHECKPOINTS.slice(b, a + 1).reverse();
}
const compose = (path: string[], edge: (from: string, to: string) => number[]) => {
  let out: number[] | undefined;
  for (let i = 1; i < path.length; i++) {
    const next = edge(path[i - 1], path[i]);
    if (out) {
      out = out.map((id) => id < 0 ? id : next[id] ?? -1);
    } else out = next;
  }
  if (!out) throw new Error(`Expected at least one registry edge: ${path.join(" -> ")}`);
  return out;
};
// Mojang's own renames (DataFixers), so a renamed block or item is the same thing on both ends.
const RENAMES: [string, string][] = [["grass", "short_grass"], ["scute", "turtle_scute"], ["cartography", "cartography_table"], ["chain", "iron_chain"], ["grass_path", "dirt_path"]];
const renamed = <T>(name: string, find: (n: string) => T | undefined): T | undefined =>
  find(name) ?? RENAMES.flatMap(([a, b]) => (name === a ? [b] : name === b ? [a] : [])).map(find).find((hit) => hit !== undefined);
const proto = (v: string) => VERSIONS.find((x) => x.name === v)?.proto ?? data[v].version.version as number;

// ---- packet schema -> compact token stream ----------------------------------
const PRIM: Record<string, string> = {
  varint: "vi", varlong: "vl", u8: "u8", i8: "i8", u16: "u16", i16: "i16", u32: "u32", i32: "i32",
  u64: "u64", i64: "i64", f32: "f32", f64: "f64", bool: "b", UUID: "uuid", void: "v",
  restBuffer: "rest", nbt: "nbt", optionalNbt: "onbt", anonymousNbt: "anbt", anonOptionalNbt: "aonbt", lpVec3: "lpv",
};
const tok = (s: unknown) => {
  const t = String(s);
  if (t === "" || /\s/.test(t)) throw new Error("bad token " + JSON.stringify(s));
  return t;
};

// minecraft-data numbers some registries wrongly (13 of 23 recipe serializers in 1.21.1, every
// particle in 1.20.4's particle type), so a table that lists a registry takes Mojang's numbers.
function mojangNumbers(v: string, mappings: Record<string, string>): Record<string, string> {
  const names = Object.values(mappings);
  if (!stocks[v] || !reported(v) || names.length < 8) return mappings;
  const bare = (n: string) => n.replace(/^minecraft:/, "");
  for (const registry of reportRegistries(stocks[v])) {
    const real = reportNames(stocks[v], registry);
    const known = new Set(real);
    if (names.filter((n) => known.has(bare(n))).length < 0.7 * Math.max(names.length, real.length)) continue;
    const prefix = names.some((n) => n.startsWith("minecraft:")) ? "minecraft:" : "";
    return Object.fromEntries(real.map((n, id) => [id, n.includes(":") ? n : prefix + n]));
  }
  return mappings;
}

// Before 1.19.3 minecraft-data leaves entity metadata types as numbers. A number means something
// else on the server, so name them (the game's serializer order) and translate by name.
const METADATA_TYPES = ["byte", "int", "float", "string", "component", "optional_component", "item_stack", "boolean",
  "rotations", "block_pos", "optional_block_pos", "direction", "optional_uuid", "optional_block_state", "compound_tag",
  "particle", "villager_data", "optional_unsigned_int", "pose"];
const METADATA_1_19 = [...METADATA_TYPES, "cat_variant", "frog_variant", "optional_global_pos", "painting_variant"];
const METADATA_1_19_3 = [...METADATA_1_19.slice(0, 2), "long", ...METADATA_1_19.slice(2)];
// The serializers each release registers; minecraft-data misses the four 1.19 added from 1.19 itself.
const metadataTypes = (v: string): string[] => {
  const p = data[v].version.version;
  return p >= 761 ? METADATA_1_19_3 : p >= 759 ? METADATA_1_19 : p >= 477 ? METADATA_TYPES : METADATA_TYPES.slice(0, 16);
};
function nameMetadataTypes(v: string, protocol: any) {
  const entry = protocol.types.entityMetadata?.[1]?.type?.[1];
  // Newer data names the entry type outright.
  if (!Array.isArray(entry)) return;
  const type = entry.flatMap((f: any) => (f.anon ? f.type[1] : [f])).find((f: any) => f.name === "type");
  // 1.12.2 and older are written by hand in their own numbers.
  if (type?.type !== "varint" || data[v].version.version <= 340) return;
  const names = metadataTypes(v);
  const cases = protocol.types.entityMetadataItem[1].fields;
  if (v === "1.19") Object.assign(cases, structuredClone(data["1.19.2"].protocol.types.entityMetadataItem[1].fields));
  if (Object.keys(cases).length !== names.length) throw new Error(`${v}: unknown entity metadata types`);
  type.type = ["mapper", { type: "varint", mappings: Object.fromEntries(names.map((n, i) => [i, n])) }];
  protocol.types.entityMetadataItem[1].fields = Object.fromEntries(Object.entries(cases).map(([i, shape]) => [names[Number(i)], shape]));
}

// Where minecraft-data's item components differ from the stock codecs: 1.21.3's reads a banner layer's pattern
// as a sound, and PotionContents has no custom name before 1.21.2.
function correctComponents(v: string, protocol: any) {
  const layer = protocol.types.BannerPatternLayer?.[1].find((f: any) => f.name === "pattern");
  if (layer?.type === "ItemSoundHolder") layer.type = ["registryEntryHolder", { baseName: "patternId", otherwise: { name: "data", type: "BannerPattern" } }];
  // minecraft-data gives 1.21.3 the lists `custom_model_data` became in 1.21.4.
  if (v === "1.21.3") protocol.types.SlotComponent[1].find((f: any) => f.name === "data").type[1].fields.custom_model_data = "varint";
  if (data[v].version.version >= 768) return;
  const potion = protocol.types.SlotComponent?.[1].find((f: any) => f.name === "data")?.type[1].fields.potion_contents;
  if (potion) potion[1] = potion[1].filter((f: any) => f.name !== "customName");
}

function emitSchema(v: string) {
  const p = structuredClone(data[v].protocol);
  correctComponents(v, p);
  nameMetadataTypes(v, p);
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
        const m = Object.entries(mojangNumbers(v, o.mappings));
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

// Missing blocks are ranked from actual registry features. Rank shape before names so a
// newer fence, pane or slab doesn't turn into a cube just because it shares a material name.
const tokens = (name: string) => new Set(name.split("_"));
const propNames = (b: any) => new Set<string>((b.states ?? []).map((p: any) => p.name));
const shared = <T>(a: Set<T>, b: Set<T>) => [...a].filter((v) => b.has(v)).length;
const bounds = (d: any, name: string): string => {
  const shape = d.blockCollisionShapes?.blocks?.[name];
  if (shape === undefined) return d.blocksByName[name].boundingBox;
  const boxes = Array.isArray(shape) ? shape : [shape];
  return boxes.every((id: number) => id === 0) ? "empty" : boxes.every((id: number) => id === 1) ? "full" : "partial";
};
function bestBlock(src: any, b: any, dst: any, candidates: any[] = dst.blocksArray) {
  const words = tokens(b.name), properties = propNames(b), shape = bounds(src, b.name);
  let winner: any, score = -Infinity;
  for (const candidate of candidates) {
    const name = candidate.name, parts = tokens(name), props = propNames(candidate);
    const match = (shape === bounds(dst, name) ? 64 : 0)
      + 8 * shared(properties, props) - Math.abs(properties.size - props.size)
      + 4 * shared(words, parts) - Math.abs(words.size - parts.size)
      + (b.material && b.material === candidate.material ? 4 : 0)
      + (b.transparent === candidate.transparent ? 2 : 0)
      + (b.emitLight === candidate.emitLight ? 1 : 0);
    if (match > score) { winner = candidate; score = match; }
  }
  if (!winner) throw new Error(`No stand-in candidates for ${b.name}`);
  return winner;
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
function blockEdge(from: string, to: string): number[] {
  const src = data[from], dst = data[to];
  const out: number[] = [];
  for (const b of src.blocksArray) {
    // 1.14 renamed the slab of smooth stone; its old name has meant the plain stone's since.
    const was = b.name === "smooth_stone_slab" ? dst.blocksByName.stone_slab : undefined;
    const target: any = renamed(b.name, (n) => dst.blocksByName[n]) ?? was ?? bestBlock(src, b, dst);
    for (let s = b.minStateId; s <= b.maxStateId; s++) {
      out[s] = stateId(target, stateProps(b, s - b.minStateId));
    }
  }
  return out;
}

// ---- Flattening boundary: real legacy numeric id and metadata registry --------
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
  // The slab of before 1.14 is the one called smooth since.
  byName.set("smooth_stone_slab", byName.get("stone_slab")!);
  return byName;
}
function numericBlockEdge(from: string, to: string): number[] {
  const src = data[from];
  const known = new Set<number>(data[to].blocksArray.map((b: any) => b.id));
  const table = new Map([...legacyBlocks()].map(([name, entries]) =>
    [name, entries.filter((e) => known.has(e.key >> 4))] as const).filter(([, entries]) => entries.length));
  const candidates = src.blocksArray.filter((b: any) => table.has(b.name));
  const out: number[] = [];
  for (const b of src.blocksArray) {
    const entries = table.get(b.name) ?? table.get(bestBlock(src, b, src, candidates).name)!;
    for (let s = b.minStateId; s <= b.maxStateId; s++) {
      const props = stateProps(b, s - b.minStateId);
      let best = entries[0], score = -Infinity;
      for (const e of entries) {
        // Which half or part of a two-cell block this is outweighs how it is turned or hinged.
        const sc = Object.entries(e.props).reduce((n, [k, v]) => n + (props[k] === v ? 1 : -1) * (k === "half" || k === "part" ? 8 : 1), 0);
        if (sc > score) { best = e; score = sc; }
      }
      out[s] = best.key;
    }
  }
  return out;
}

// ---- name-matched id maps ------------------------------------------------------
// Id registries are read from each version's own Mojang report, which starts with 1.14.
const reported = (v: string) => proto(v) >= 477;
const stocks: Record<string, Stock> = {};
// A version seen for the first time runs Mojang's data generator and a stock server, so each is made by its own
// process, several at once; `stock` then only reads the cache.
const missing = CLIENTS.filter((v) => !NUMERIC.includes(v));
await Promise.all(Array.from({ length: Math.min(6, availableParallelism()) }, async () => {
  for (let v = missing.shift(); v !== undefined; v = missing.shift()) {
    const child = Bun.spawn(["bun", join(import.meta.dirname, "stock.ts"), v], { stdout: "ignore", stderr: "pipe" });
    const [code, errors] = await Promise.all([child.exited, new Response(child.stderr).text()]);
    if (code !== 0) throw new Error(`stock ${v} failed:\n${errors.slice(-3000)}`);
  }
}));
for (const v of CLIENTS) if (!NUMERIC.includes(v)) stocks[v] = await stock(v);
for (const v of DRAFTED) data[v] = { ...data[v], ...reportedBlocks(reportBlocks(stocks[v]), reportNames(stocks[v], "block")) };
// What a stock server of a release without a registry report says, sent as it is.
const unreported = (v: string) => !NUMERIC.includes(v) && !reported(v);
const REPORT: Record<string, string> = { item: "item", entity: "entity_type", sound: "sound_event", particle: "particle_type", block_entity: "block_entity_type", menu: "menu" };
const SOUNDS_OF: Record<string, string> = { "1.9": "1.9.4", "1.9.2": "1.9.4", "1.11": "1.11.2", "1.12": "1.12.2", "1.12.1": "1.12.2", "1.13": "1.13.2", "1.13.1": "1.13.2" };
const registry = (v: string, kind: keyof typeof REPORT): string[] => {
  if (stocks[v] && reported(v)) return reportNames(stocks[v], REPORT[kind]);
  const d = data[v];
  // 1.13 numbers objects apart from mobs under colliding ids; this table is the mobs'. Objects are numbered by
  // name at run time (`object_type`).
  const list: any[] = kind === "item" ? d.itemsArray : kind === "entity" ? d.entitiesArray.filter((e: any) => e.type !== "object")
    // minecraft-data lists one sound registry per family; SOUNDS_OF names whose a release shares.
    : kind === "particle" ? d.particlesArray : data[SOUNDS_OF[v] ?? v].soundsArray;
  const out: string[] = [];
  for (const e of list) out[e.id] = e.name;
  return out;
};
/** Server id to client id by name; -1 where the client has nothing of that name. */
function nameMap(from: string, to: string, kind: keyof typeof REPORT, key = (n: string) => n): number[] {
  const ids = new Map<string, number>();
  registry(to, kind).forEach((n, id) => ids.set(key(n), id));
  return Array.from(registry(from, kind), (name) => {
    if (name === undefined) return -1;
    return renamed(name, (n) => ids.get(key(n))) ?? -1;
  });
}

const MOVED_SOUNDS: Record<string, string> = {
  "block.chest.open": "random.chestopen", "block.chest.close": "random.chestclosed",
  "block.ender_chest.open": "random.chestopen", "block.ender_chest.close": "random.chestclosed",
};
// 1.8 names sounds only in its assets, and plays them by that name.
const oldSounds: string[] = [];
// A sound the client calls something else is the event that plays the most of the same files.
async function soundMap(to: string): Promise<number[]> {
  const [here, there] = [await soundFiles(SERVER), await soundFiles(to)];
  if (to === "1.8.9") oldSounds.push(...[...there.keys()].sort());
  const names = to === "1.8.9" ? oldSounds : registry(to, "sound");
  const path = to === "1.8.9" ? registry(SERVER, "sound").map((n) => names.indexOf(n)) : nameMap(SERVER, to, "sound");
  const server = registry(SERVER, "sound");
  return path.map((id, from) => {
    if (id >= 0) return id;
    // 1.9 moved these recordings to new files as it renamed them, so no file says they are the same.
    const known = to === "1.8.9" ? MOVED_SOUNDS[server[from]] : undefined;
    if (known) return names.indexOf(known);
    const files = here.get(server[from]) ?? new Set<string>();
    const words = tokens(server[from].replaceAll(".", "_"));
    let best = -1, score = 0;
    names.forEach((name, at) => {
      const theirs = there.get(name);
      if (!theirs) return;
      const common = shared(files, theirs);
      if (!common) return;
      // Closest file set first; among events that share it, the closest name.
      const match = common / (files.size + theirs.size - common) * 1000 + shared(words, tokens(name.replaceAll(".", "_")));
      if (match > score) { best = at; score = match; }
    });
    return best;
  });
}

// An entity the client lacks is shown as the one closest in kind, hitbox and name.
function entityMap(to: string): number[] {
  const src = data[SERVER], dst = data[to];
  const path = nameMap(SERVER, to, "entity");
  const names = registry(SERVER, "entity");
  const theirs = registry(to, "entity");
  return path.map((id, from) => {
    if (id >= 0) return id;
    const e = src.entitiesByName[names[from]];
    let best = -1, score = -Infinity;
    theirs.forEach((name, at) => {
      const c = dst.entitiesByName[name];
      if (!c || name === "player" || name === "ender_dragon" || name === "wither") return;
      const match = (e.type === c.type ? 16 : 0) + (e.category === c.category ? 8 : 0)
        - 12 * (Math.abs(e.width - c.width) + Math.abs(e.height - c.height))
        + 6 * shared(tokens(e.name), tokens(c.name));
      if (match > score) { best = at; score = match; }
    });
    if (best < 0) throw new Error(`No stand-in entity for ${names[from]} on ${to}`);
    return best;
  });
}

// Numeric items: (id << 16 | damage). Items 1.12.2 lacks become a numbered unbreakable diamond hoe
// that the generated resource pack retextures. 1.8 cannot retexture by durability, so there an item
// it lacks looks like the nearest one it has and is told apart by a tag; `custom` lists both.
const DIAMOND_HOE = 293;
function numericItems(to: string, blocks: number[]) {
  const src = data[SERVER], old = data[to];
  const known = new Set<number>([...old.itemsArray, ...old.blocksArray].map((e: any) => e.id));
  const byFlat = new Map<string, number>();
  for (const [k, v] of Object.entries(legacy.items as Record<string, string>)) {
    const [id, meta] = k.split(":").map(Number);
    const st = parseState(v);
    if (known.has(id) && !byFlat.has(st.name)) byFlat.set(st.name, id * 65536 + meta);
  }
  // A 1.12 name only stands for a server item when the flattening didn't give that id to another
  // one: 1.12's `stone_stairs` is today's `cobblestone_stairs`, its `pumpkin` today's `carved_pumpkin`.
  const claimed = new Set(byFlat.values());
  for (const e of old.itemsArray) if (!byFlat.has(e.name) && !claimed.has(e.id * 65536)) byFlat.set(e.name, e.id * 65536);
  // What the game's own upgrader makes of each old name and data value, turned round, outranks the flattening's
  // block table: a bed or a sign was never its block. Of several old things with one new name, the one spelled like it
  // goes first, then the first listed.
  const upgraded = new Set<string>();
  const table = readFileSync(new URL("../../blood-server/mc-proto/old_names.blood", import.meta.url), "utf8");
  const rows = new RegExp(`ITEMS_1_${to === "1.8.9" ? 8 : 12}: str = "(.*)"`).exec(table)![1].split("|").map((row) => /^(\w+)\.(\d+)=(\w+);(.*)/.exec(row)!);
  // A damage shown no differently is no thing of its own.
  const plain = new Map(rows.filter((m) => m[2] === "0").map((m) => [m[1], m[4]]));
  const spelled = ([, name, , now]: string[]) => (name?.replaceAll("_", "") === now?.replaceAll("_", "") ? 0 : 1);
  for (const [, name, damage, now, shown] of rows.sort((a, b) => spelled(a) - spelled(b))) {
    const was: any = old.itemsByName[name] ?? old.blocksByName[name];
    if (!was || upgraded.has(now) || (damage !== "0" && shown === plain.get(name))) continue;
    upgraded.add(now);
    byFlat.set(now, was.id * 65536 + Number(damage));
  }
  const out: number[] = [];
  const custom: { id: number; name: string; display: string; base: number; key: number; block: boolean }[] = [];
  const have = src.itemsArray.filter((e: any) => e.id && byFlat.has(e.name));
  for (const e of have) out[e.id] = byFlat.get(e.name)!;
  const likeness = (a: string, b: string) => 4 * shared(tokens(a), tokens(b)) - Math.abs(tokens(a).size - tokens(b).size);
  for (const e of src.itemsArray) {
    if (byFlat.has(e.name)) continue;
    const key = custom.length + 1;
    const block = src.blocksByName[e.name];
    let base = DIAMOND_HOE * 65536, damage = key;
    if (to === "1.8.9") {
      damage = 0;
      const stand = block ? (blocks[block.defaultState] >> 4) * 65536 + (blocks[block.defaultState] & 15) : 0;
      const alike = have.reduce((best: any, c: any) => likeness(e.name, c.name) > likeness(e.name, best.name) ? c : best);
      // With no shared word to go by, a diamond hoe it is.
      base = stand >= 65536 && known.has(Math.floor(stand / 65536)) ? stand
        : shared(tokens(e.name), tokens(alike.name)) ? out[alike.id] : DIAMOND_HOE * 65536;
    }
    custom.push({ id: e.id, name: e.name, display: e.displayName, base: Math.floor(base / 65536), key, block: !!block });
    out[e.id] = base + damage;
  }
  for (let i = 0; i < out.length; i++) out[i] ??= 0;
  if (custom.length > 1500) throw new Error("diamond hoe damage range exhausted");
  return { out, custom };
}

// Living entities only: 1.12 spawns everything else as a numbered object, and minecraft-data
// labels those "mob" too. Mobs keep their 1.12 numeric ids (1.8 shares them); names that changed
// since are bridged, and a mob the old game lacks is shown as the closest one it has.
function legacyMobs(to: string): number[] {
  const living = (e: any) => e.category === "Hostile mobs" || e.category === "Passive mobs";
  const alias: Record<string, string> = { evoker: "evocation_illager", vindicator: "vindication_illager", illusioner: "illusion_illager", iron_golem: "villager_golem", snow_golem: "snowman", zombified_piglin: "zombie_pigman" };
  const known = new Set<number>(data[to].entitiesArray.map((e: any) => e.internalId ?? e.id));
  const all = data["1.12.2"].entitiesArray.filter((e: any) => e.type === "mob" && living(e) && known.has(e.internalId ?? e.id));
  const old = all.filter((e: any) => e.name !== "ender_dragon" && e.name !== "wither");
  const byName = new Map<string, any>(all.map((e: any) => [e.name, e]));
  const out: number[] = [];
  for (const e of data[SERVER].entitiesArray) {
    const same = byName.get(alias[e.name] ?? e.name);
    if (same) { out[e.id] = same.internalId ?? same.id; continue; }
    if (!living(e)) continue;
    let best: any, score = -Infinity;
    for (const c of old) {
      const match = (e.type === "hostile" ? c.category === "Hostile mobs" : c.category === "Passive mobs") ? 16 : 0;
      const total = match - 12 * (Math.abs(e.width - c.width) + Math.abs(e.height - c.height)) + 6 * shared(tokens(e.name), tokens(c.name));
      if (total > score) { best = c; score = total; }
    }
    out[e.id] = best.internalId ?? best.id;
  }
  return Array.from(out, (id) => id ?? 0);
}

// Items newer than `to`: CustomModelData on a stand-in base item.
function customItems(to: string) {
  const src = data[SERVER], dst = data[to];
  const path = nameMap(SERVER, to, "item");
  const theirs = registry(to, "item");
  const out: { id: number; name: string; display: string; base: string; cmd: number; block: boolean }[] = [];
  const newer = newerItems.map(({ entry }, i) => ({ ...entry, id: FIRST_ITEM + i, newer: true }));
  for (const e of [...src.itemsArray, ...newer]) {
    if (e.newer ? dst.itemsByName[e.name] : path[e.id] >= 0) continue;
    // A single ordinary stackable carrier. Its model overrides distinguish every missing item.
    const base = "paper";
    if (theirs.indexOf(base) !== dst.itemsByName[base].id) throw new Error(`${to}: carrier item ids disagree`);
    out.push({ id: e.id, name: e.name, display: e.displayName, base, cmd: 7300 + out.length, block: !!src.blocksByName[e.name] || newerBlocks.some((b) => b.entry.name === e.name) });
  }
  return out;
}

// 1.17 holds whatever height its dimension types declare, so it sees the server's whole world.
function tallDimensions(codec: any) {
  const types = codec.value["minecraft:dimension_type"].value.value.value.value;
  for (const { name, element } of types) {
    if (name.value !== "minecraft:overworld" && name.value !== "minecraft:overworld_caves") continue;
    Object.assign(element.value, { min_y: { type: "int", value: -64 }, height: { type: "int", value: 384 }, logical_height: { type: "int", value: 384 } });
  }
}

const ALWAYS_WET = new Set(["water", "lava", "kelp", "kelp_plant", "seagrass", "tall_seagrass", "bubble_column"]);
function fluidStates(): number[] {
  const out: number[] = [];
  for (const b of data[SERVER].blocksArray) {
    for (let s = b.minStateId; s <= b.maxStateId; s++) {
      out[s] = ALWAYS_WET.has(b.name) || stateProps(b, s - b.minStateId).waterlogged === "true" ? 1 : 0;
    }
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
    `// @generated by gen/generate.ts from PrismarineJS/minecraft-data ${require("minecraft-data/package.json").version} (MIT). Do not edit.\nnamespace refract\n\n${body}\n\npub fn ${fn}() -> str {\n    let out = ""\n${parts.map((_, i) => `    ${fn}_part${i}(mut out)`).join("\n")}\n    out\n}\n`);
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

// ---- blocks and items newer than the server's ------------------------------------
// The server numbers them after its own, in the order releases brought them, each as the newest release has it. Every
// client's tables carry them on, by name.
type Extra = { entry: any; of: string };
const extras = (list: "blocksArray" | "itemsArray", own: "blocksByName" | "itemsByName") => {
  const found = new Map<string, Extra>();
  for (const v of CLIENTS.slice(CLIENTS.indexOf(SERVER) + 1)) {
    for (const entry of data[v][list]) if (!renamed(entry.name, (n) => server[own][n])) found.set(entry.name, { entry, of: v });
  }
  return [...found.values()];
};
const newerBlocks = extras("blocksArray", "blocksByName"), newerItems = extras("itemsArray", "itemsByName");
// Block entity types go the same way; the server's own table of them says their order.
const newerBlockEntities = /NEWER_BLOCK_ENTITIES: str = "([^"]*)"/.exec(readFileSync(new URL("../../blood-server/mc-world/newer_block_entities.blood", import.meta.url), "utf8"))![1].split(" ");
// And kinds of entity, `name nature width height ...`, in the order of the server's own table of them. A client that lacks one
// sees what it sees for the server's kind nearest in size and name.
const newerEntities = /NEWER_ENTITY_KINDS: str = "([^"]*)"/.exec(readFileSync(new URL("../../blood-server/mc-world/newer_entities.blood", import.meta.url), "utf8"))![1].split("|").map((row) => {
  const [name, nature, width, height] = row.split(" "), living = nature.includes("l");
  let like = 0, score = -Infinity;
  for (const e of server.entitiesArray) {
    if (["player", "ender_dragon", "wither", "armor_stand"].includes(e.name) || living !== (e.category === "Hostile mobs" || e.category === "Passive mobs")) continue;
    const match = 6 * shared(tokens(name), tokens(e.name)) - 12 * (Math.abs(+width - e.width) + Math.abs(+height - e.height));
    if (match > score) { like = e.id; score = match; }
  }
  return { name, living, like };
});
const carryEntities = (table: number[], theirs: string[]) => [...table, ...newerEntities.map((e) => { const own = theirs.indexOf(e.name); return own >= 0 ? own : table[e.like]; })];
const FIRST_STATE = Math.max(...server.blocksArray.map((b: any) => b.maxStateId)) + 1;
const FIRST_ITEM = Math.max(...server.itemsArray.map((e: any) => e.id)) + 1;
function carryBlocks(table: number[], to: string) {
  const dst = data[to];
  let first = FIRST_STATE;
  for (const { entry, of } of newerBlocks) {
    const target: any = dst.blocksByName[entry.name] ?? bestBlock(data[of], entry, dst);
    for (let s = entry.minStateId; s <= entry.maxStateId; s++) table[first++] = stateId(target, stateProps(entry, s - entry.minStateId));
  }
}
writeFileSync(new URL("../../blood-server/mc-proto/newer_content.blood", import.meta.url), [
  "/// GENERATED by ../../blood-refract/gen/generate.ts from the newer releases' own reports and minecraft-data. Do not edit. @generated",
  "namespace mc_proto", "",
  "/// Blocks newer than 1.21.1, in the order the server numbers them: name, which state a bare name means, light given,",
  "/// light stopped, and each property's values.", "///", "/// @derived net/minecraft/world/level/block/Blocks.<clinit>",
  `pub const NEWER_BLOCKS: str = "${newerBlocks.map(({ entry: b }) => [b.name, b.defaultState - b.minStateId, b.emitLight ?? 0, b.filterLight ?? (b.transparent ? 0 : 15),
    (b.states ?? []).map((p: any) => `${p.name}=${propValues(p).join(",")}`).join(";")].join(":")).join(" ")}"`, "",
  "/// Items newer than 1.21.1, in the order the server numbers them: name, most to a stack, English name.", "///",
  "/// @derived net/minecraft/world/item/Items.<clinit>",
  `pub const NEWER_ITEMS: str = "${newerItems.map(({ entry: i }) => `${i.name}:${i.stackSize}:${i.displayName}`).join("|")}"`, "",
].join("\n"));

for (const v of CLIENTS) {
  if (v === SERVER) continue;
  const p = proto(v), dst = data[v];
  const lines: string[] = [];
  const table = (tag: string, values: number[]) => lines.push(...wrapWords(tag, rle(values)));
  if (NUMERIC.includes(v)) {
    const old = VERSIONS.find((x) => x.name === v)!.as ?? v;
    const blocks = compose([...route(SERVER, "1.13.2"), old], (a, b) => b === old ? numericBlockEdge(a, b) : blockEdge(a, b));
    table("B", blocks);
    const { out, custom } = numericItems(v, blocks);
    table("I", out);
    for (const c of custom) lines.push(`C ${c.id} ${c.name} ${c.base} ${c.key} ${c.block ? 1 : 0} ${c.display}`);
    table("E", carryEntities(server.entitiesArray.map((_: any, id: number) => legacyMobs(v)[id] ?? 0), []));
    // Particle names lost their underscores' places at the flattening.
    table("P", nameMap(SERVER, v, "particle", (n) => n.replaceAll("_", "").toLowerCase()));
  } else {
    const carried = compose(route(SERVER, VERSIONS.find((x) => x.name === v)!.as ?? v), blockEdge);
    carryBlocks(carried, v);
    table("B", carried);
    // From 26.3 there are more than 2^15 block states, so a section entry takes a 16th bit.
    const states = Math.max(...dst.blocksArray.map((b: any) => b.maxStateId)) + 1;
    if (proto(v) >= 775) lines.push(`W ${Math.ceil(Math.log2(states))}`);
    const custom = customItems(v);
    const items = nameMap(SERVER, v, "item");
    for (const c of custom) items[c.id] = dst.itemsByName[c.base].id;
    newerItems.forEach(({ entry }, i) => (items[FIRST_ITEM + i] = dst.itemsByName[entry.name]?.id ?? items[FIRST_ITEM + i]));
    table("I", items);
    for (const c of custom) lines.push(`C ${c.id} ${c.name} ${dst.itemsByName[c.base].id} ${c.cmd} ${c.block ? 1 : 0} ${c.display}`);
    table("E", carryEntities(entityMap(v), registry(v, "entity")));
    // Serverbound items map back by name.
    const back = nameMap(v, SERVER, "item").map((id) => Math.max(id, 0));
    newerItems.forEach(({ entry }, i) => { const theirs = dst.itemsByName[entry.name]?.id; if (theirs !== undefined) back[theirs] = FIRST_ITEM + i; });
    table("R", back);
    table("P", nameMap(SERVER, v, "particle"));
    const types = registry(v, "block_entity");
    table("T", [...nameMap(SERVER, v, "block_entity"), ...newerBlockEntities.map((n) => types.indexOf(n))]);
    // Before 1.19 mobs (armour stands included) have their own spawn packet.
    if (proto(v) < 759) {
      const living = (e: any) => e.name === "armor_stand" || e.name !== "evoker_fangs" && (e.category === "Hostile mobs" || e.category === "Passive mobs");
      const out: number[] = [];
      for (const e of server.entitiesArray) out[e.id] = living(e) ? 1 : 0;
      table("L", [...Array.from(out, (x) => x ?? 0), ...newerEntities.map((e) => (e.living ? 1 : 0))]);
    }
    // Serializers the client lacks must never reach it.
    // 1.13 names its serializers bare; its packet layout lists them.
    if (!reported(v)) {
      const recipe = dst.protocol.play.toClient.types.packet_declare_recipes[1][0].type[1].type[1];
      lines.push(`S ${Object.keys(recipe.find((f: any) => f.name === "data").type[1].fields).join(" ")}`);
    }
    if (reported(v)) {
      const serializers = reportNames(stocks[v], "recipe_serializer");
      if (reportNames(stocks[SERVER], "recipe_serializer").some((n) => !serializers.includes(n))) lines.push(`S ${serializers.join(" ")}`);
    }
    // A client without the crafter shows its 3x3 grid as a dropper.
    if (reported(v)) {
      const menus = nameMap(SERVER, v, "menu");
      const dropper = registry(v, "menu").indexOf("generic_3x3");
      table("M", menus.map((id) => id < 0 ? dropper : id));
    }
    // Clients that read components number the armour trims by their own registries.
    if (proto(v) >= 766) {
      for (const [tag, kind] of [["X", "trim_material"], ["Y", "trim_pattern"]]) {
        const keys = (of: string) => stocks[of].capture!.registries[`minecraft:${kind}`].entries.map((e) => e.key);
        const theirs = keys(v);
        table(tag, keys(SERVER).map((name) => theirs.indexOf(name)));
      }
    }
    // Where the client keeps enchantments built in, their ids are its own, not the server's order.
    if (reported(v) && reportHas(stocks[v], "data_component_type") && reportHas(stocks[v], "enchantment")) {
      lines.push(`N ${reportNames(stocks[v], "enchantment").join(" ")}`);
    }
    if (!dst.protocol.configuration) {
      // Before 1.16 a dimension is a number, and there is no codec to send.
      const codec = dst.loginPacket?.dimensionCodec;
      if (proto(v) === 755 || proto(v) === 756) tallDimensions(codec);
      if (proto(v) >= 735) lines.push("J " + JSON.stringify(codec).replaceAll(`"#`, `"\\u0023`));
      lines.push("G " + playTags(v, stocks[v].reports, stocks[v].data, codec, stocks[v].capture!.tags));
    }
  }
  // 26.1 counts the fluid cells of each section it is sent: which server states hold one.
  if (proto(v) >= 775) table("F", fluidStates());
  table("Q", await soundMap(v));
  if (v === "1.8.9") lines.push(...wrapWords("V", oldSounds.join(" ")));
  emitFile(`maps_${p}`, `maps_${p}`, lines.join("\n"));
  if (dst.protocol.configuration) writeConfig(v, stocks[v].reports, stocks[v].data, stocks[v].capture!);
}

// Server-side names, for resource-pack and window titles.
emitFile("names_767", "names_767",
  [...server.itemsArray.map((e: any) => `I ${e.id} ${e.name} ${e.displayName}`),
   ...newerItems.map(({ entry: e }, i) => `I ${FIRST_ITEM + i} ${e.name} ${e.displayName}`),
   ...server.entitiesArray.map((e: any) => `E ${e.id} ${e.name}`),
   ...newerEntities.map((e, i) => `E ${server.entitiesArray.length + i} ${e.name}`),
   ...reportNames(stocks[SERVER], "block_entity_type").map((n, id) => `B ${id} ${n}`),
   ...reportNames(stocks[SERVER], "potion").map((n, id) => `P ${id} ${n}`),
   ...server.biomesArray.map((e: any) => `O ${e.id} ${e.name}`)].join("\n"));

// The version list itself, so no Blood code names a version's tables. A release in `also` speaks
// another one's wire format under its own number, and shares its tables.
const listed = VERSIONS.flatMap((v) => [
  ...Object.entries(v.also ?? {}).map(([name, p]) => ({ name, proto: p, tables: proto(v.name), of: v.name })),
  { name: v.name, proto: proto(v.name), tables: proto(v.name), of: v.name },
]).sort((a, b) => a.proto - b.proto);
const newer = listed.filter((v) => v.of !== SERVER);
const configured = newer.filter((v) => data[v.of].protocol.configuration);
const arms = (list: typeof listed, call: (v: typeof listed[number]) => string, otherwise: string) =>
  list.map((v) => `    if proto == ${v.proto} { return ${call(v)} }`).join("\n") + `\n    ${otherwise}`;
writeFileSync(new URL("../tables/versions.blood", import.meta.url),
  `// @generated by gen/generate.ts. Do not edit.
namespace refract

pub fn client_protocols() -> Vec<i32> { [${listed.map((v) => v.proto).join(", ")}] }

/// The newest release a client can be of.
pub const NEWEST_PROTO: i32 = ${listed.at(-1)!.proto}

pub const VERSION_LIST: str = "${listed.map((v) => v.name).join(", ")}"

pub fn version_name(proto: i32) -> str {
${arms(listed, (v) => `"${v.name}"`, `"protocol $proto"`)}
}

pub fn pack_format(proto: i32) -> u64 {
${arms(listed, (v) => `${VERSIONS.find((x) => x.name === v.of)!.pack}`, "0")}
}

pub fn schema_text(proto: i32) -> str {
${arms(listed, (v) => `schema_${v.tables}()`, `""`)}
}

pub fn maps_text(proto: i32) -> str {
${arms(newer, (v) => `maps_${v.tables}()`, `""`)}
}

pub fn config_hex(proto: i32) -> Vec<Vec<str>> {
${arms(configured, (v) => `config_${v.tables}()`, "[]")}
}

pub fn registry_keys_text(proto: i32) -> str {
${arms(configured, (v) => `registry_keys_${v.tables}()`, `""`)}
}
`);
console.log("tables written");
