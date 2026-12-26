// What a recorded session showed the player, as facts that can be set side by side: `key` is a thing
// (a slot, a block, a cow's health), `value` what became of it. States keep their last value; events
// (a sound, a blow, a line of chat) just happened. Entity ids, window ids, positions chosen by chance
// and clocks never become facts. Both stock's packets and MC Hyper's are read by this same code.
import { createHash } from "node:crypto";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { gunzipSync, inflateSync } from "node:zlib";

export type Facet = "world" | "player" | "entities" | "effects" | "commands" | "join" | "chunks" | "motion" | "light" | "time" | "roaming";
/** Told of a session as a whole, not of its steps. */
export const WHOLE = new Set<Facet>(["join", "chunks", "roaming", "light"]);
export type Fact = { at: number; facet: Facet; key: string; value: string; event: boolean; open?: [string, number] };
export type Frame = { at: number; from: "server" | "client"; data: Buffer };
export type Names = Record<string, string>;

const hash = (b: Buffer | string) => createHash("sha1").update(b).digest("hex").slice(0, 16);
/** A measured value: `within` is how far off MC Hyper's may be, `alike` how far apart stock's own takes may lie before it is chance. */
export const about = (numbers: number[], within: number, alike = within / 10) => `~${numbers.map((n) => Number(n.toFixed(4))).join(" ")}±${within}/${alike}`;
const short = (b: Buffer) => (b.length <= 24 ? b.toString("hex") : `${b.length}b ${hash(b)}`);

export class Reader {
  at = 0;
  constructor(readonly data: Buffer) {}
  get left() { return this.data.length - this.at; }
  need(n: number) {
    if (n < 0 || this.at + n > this.data.length) throw new Error("past the end of a packet");
    return (this.at += n) - n;
  }
  byte = () => this.data[this.need(1)];
  sbyte = () => this.data.readInt8(this.need(1));
  short = () => this.data.readInt16BE(this.need(2));
  int = () => this.data.readInt32BE(this.need(4));
  long = () => this.data.readBigInt64BE(this.need(8));
  float = () => this.data.readFloatBE(this.need(4));
  double = () => this.data.readDoubleBE(this.need(8));
  bytes = (n: number) => { const s = this.need(n); return this.data.subarray(s, s + n); };
  rest = () => this.bytes(this.left);
  varint() {
    let value = 0;
    for (let shift = 0; shift < 35; shift += 7) {
      const b = this.byte();
      value |= (b & 127) << shift;
      if (!(b & 128)) break;
    }
    return value | 0;
  }
  varlong() {
    let value = 0n;
    for (let shift = 0n; shift < 70n; shift += 7n) {
      const b = this.byte();
      value |= BigInt(b & 127) << shift;
      if (!(b & 128)) break;
    }
    return value;
  }
  string = () => this.bytes(this.varint()).toString("utf8");
  position() {
    const v = this.long();
    return [Number(v >> 38n), Number(BigInt.asIntN(12, v)), Number(BigInt.asIntN(26, v >> 12n))] as const;
  }
}

// ---- NBT ---------------------------------------------------------------------------------------

export type Nbt = string | number | Nbt[] | { [k: string]: Nbt };

export function nbtPayload(r: Reader, type: number): Nbt {
  switch (type) {
    case 1: return r.sbyte();
    case 2: return r.short();
    case 3: return r.int();
    case 4: return `${r.long()}L`;
    case 5: return Number(r.float().toPrecision(6));
    case 6: return Number(r.double().toPrecision(9));
    case 7: return `bytes ${short(r.bytes(r.int()))}`;
    case 8: return r.bytes(r.data.readUInt16BE(r.need(2))).toString("utf8");
    case 9: {
      const kind = r.byte(), n = r.int();
      return Array.from({ length: n }, () => nbtPayload(r, kind));
    }
    case 10: {
      const out: { [k: string]: Nbt } = {};
      for (let kind = r.byte(); kind !== 0; kind = r.byte()) {
        const name = r.bytes(r.data.readUInt16BE(r.need(2))).toString("utf8");
        out[name] = nbtPayload(r, kind);
      }
      return out;
    }
    case 11: return Array.from({ length: r.int() }, () => r.int());
    case 12: return Array.from({ length: r.int() }, () => `${r.long()}`);
    default: throw new Error(`nbt type ${type}`);
  }
}

/** A tag as the network sends it: a type and no name. */
const networkNbt = (r: Reader): Nbt => { const t = r.byte(); return t === 0 ? "" : nbtPayload(r, t); };

export function fileNbt(raw: Buffer): { [k: string]: Nbt } {
  const r = new Reader(raw[0] === 0x1f ? gunzipSync(raw) : raw);
  if (r.byte() !== 10) throw new Error("not a compound");
  r.bytes(r.data.readUInt16BE(r.need(2)));
  return nbtPayload(r, 10) as { [k: string]: Nbt };
}

/** The same text for the same tag, whatever order its entries came in. */
export function canon(v: Nbt): string {
  if (Array.isArray(v)) return `[${v.map(canon).join(",")}]`;
  if (typeof v === "object") return `{${Object.keys(v).sort().map((k) => `${k}:${canon(v[k])}`).join(",")}}`;
  return typeof v === "string" ? JSON.stringify(v) : String(v);
}

/** The particle a mob effect swirls as, in the particle registry. */
const ENTITY_EFFECT = 20;

/** A list `canon` wrote whose order means nothing, sorted. */
export function unordered(list: string): string {
  const parts: string[] = [];
  let depth = 0, from = 1;
  for (let i = 1; i < list.length; i++) {
    if ("[{".includes(list[i])) depth++;
    else if (depth && "]}".includes(list[i])) depth--;
    else if (!depth && ",]".includes(list[i])) { if (i > from) parts.push(list.slice(from, i)); from = i + 1; }
  }
  return `[${parts.sort().join(",")}]`;
}

/** The words of a text component; a plain string and `{text:…}` are the same words. */
export function words(v: Nbt): string {
  if (Array.isArray(v)) return v.map(words).join("");
  if (typeof v !== "object") return String(v);
  const own = v.translate !== undefined ? `${v.translate}(${((v.with ?? []) as Nbt[]).map(words).join(", ")})` : String(v.text ?? "");
  return own + ((v.extra ?? []) as Nbt[]).map(words).join("");
}

// ---- items -------------------------------------------------------------------------------------

const list = <T>(r: Reader, one: () => T) => Array.from({ length: r.varint() }, one);
const optional = (r: Reader, one: () => void) => { if (r.byte()) one(); };

/** Reads past one component; what this does not know throws, and the packet is then compared whole. */
function component(r: Reader, id: number): void {
  if ([1, 2, 3, 8, 13, 16, 26, 28, 41, 50].includes(id)) r.varint();
  else if ([0, 5, 6, 19, 27, 36, 37, 38, 39, 43, 55, 56].includes(id)) networkNbt(r);
  else if ([4, 18].includes(id)) r.byte();
  else if ([14, 15, 17, 21].includes(id)) return;
  else if (id === 7) list(r, () => networkNbt(r));
  else if (id === 9 || id === 23) { list(r, () => { r.varint(); r.varint(); }); r.byte(); }
  else if (id === 24) { r.int(); r.byte(); }
  else if (id === 25) r.int();
  else if (id === 29 || id === 30 || id === 52) list(r, () => itemBytes(r));
  else if (id === 31) { optional(r, () => r.varint()); optional(r, () => r.int()); if (r.varint()) throw new Error("custom potion effects"); }
  else if (id === 33) list(r, () => { r.string(); optional(r, () => r.string()); });
  else if (id === 34) {
    r.string(); optional(r, () => r.string()); r.string(); r.varint();
    list(r, () => { networkNbt(r); optional(r, () => networkNbt(r)); });
    r.byte();
  } else if (id === 48) r.string();
  else if (id === 51) list(r, () => r.varint());
  else if (id === 53) list(r, () => { r.string(); r.string(); });
  else throw new Error(`item component ${id}`);
}

function itemBytes(r: Reader): { count: number; id: number; parts: string[] } {
  const count = r.varint();
  if (count <= 0) return { count: 0, id: 0, parts: [] };
  const id = r.varint(), added = r.varint(), removed = r.varint();
  const parts: string[] = [];
  for (let i = 0; i < added; i++) {
    const from = r.at, kind = r.varint();
    component(r, kind);
    parts.push(`${kind}=${short(r.data.subarray(from, r.at))}`);
  }
  for (let i = 0; i < removed; i++) parts.push(`-${r.varint()}`);
  return { count, id, parts: parts.sort() };
}

// ---- chunks ------------------------------------------------------------------------------------

const DARK = Buffer.alloc(2048), OPEN = Buffer.alloc(2048, 0xff);
type Paletted = { bits: number; palette: number[] | null; one: number; from: number };

class Chunk {
  readonly sections: { count: number; states: Paletted; biomes: Paletted }[] = [];
  readonly entities: { key: string; value: string }[] = [];
  readonly heightmaps: string;
  readonly light: Buffer;
  constructor(readonly data: Buffer, readonly x: number, readonly z: number, r: Reader) {
    this.heightmaps = canon(networkNbt(r));
    const size = r.varint(), end = r.at + size;
    while (r.at < end) {
      const count = r.short();
      const states = this.container(r, 8, 4), biomes = this.container(r, 3, 1);
      this.sections.push({ count, states, biomes });
    }
    for (let n = r.varint(); n > 0; n--) {
      const xz = r.byte(), y = r.short(), type = r.varint();
      this.entities.push({ key: `${x * 16 + (xz >> 4)} ${y} ${z * 16 + (xz & 15)}`, value: `${type} ${canon(networkNbt(r))}` });
    }
    this.light = r.rest();
  }
  container(r: Reader, most: number, least: number): Paletted {
    const bits = r.byte();
    let palette: number[] | null = null, one = -1, wide = bits;
    if (bits === 0) one = r.varint();
    else if (bits <= most) { palette = list(r, () => r.varint()); wide = Math.max(bits, least); }
    const longs = r.varint(), from = r.at;
    r.bytes(longs * 8);
    return { bits: wide, palette, one, from };
  }
  value(p: Paletted, index: number): number {
    if (p.one >= 0) return p.one;
    const per = Math.floor(64 / p.bits), word = this.data.readBigUInt64BE(p.from + Math.floor(index / per) * 8);
    const raw = Number((word >> BigInt((index % per) * p.bits)) & ((1n << BigInt(p.bits)) - 1n));
    return p.palette ? p.palette[raw] : raw;
  }
  /** Every value of a container, unpacked with whole numbers: the bits are read once, not per block. */
  all(p: Paletted, size: number): Uint16Array {
    const out = new Uint16Array(size);
    if (p.one >= 0) return out.fill(p.one);
    const per = Math.floor(64 / p.bits), mask = (1 << p.bits) - 1;
    for (let i = 0, at = p.from; i < size; at += 8) {
      const high = this.data.readUInt32BE(at), low = this.data.readUInt32BE(at + 4);
      for (let k = 0; k < per && i < size; k++, i++) {
        const shift = k * p.bits;
        const raw = (shift >= 32 ? high >>> (shift - 32) : shift === 0 ? low : (low >>> shift) | (high << (32 - shift))) & mask;
        out[i] = p.palette ? p.palette[raw] : raw;
      }
    }
    return out;
  }
  block(x: number, y: number, z: number, bottom: number): number {
    const s = this.sections[(y - bottom) >> 4];
    return s ? this.value(s.states, ((y & 15) << 8) | ((z & 15) << 4) | (x & 15)) : 0;
  }
  facts(): [string, string][] {
    const at = `${this.x} ${this.z}`;
    const over = (pick: (s: Chunk["sections"][0]) => Paletted, size: number) => {
      const h = createHash("sha1");
      for (const s of this.sections) h.update(new Uint8Array(this.all(pick(s), size).buffer));
      return h.digest("hex").slice(0, 16);
    };
    const [sky, block] = this.lit();
    return [
      [`blocks ${at}`, over((s) => s.states, 4096)], [`biomes ${at}`, over((s) => s.biomes, 64)],
      [`heightmaps ${at}`, hash(this.heightmaps)], [`skylight ${at}`, sky], [`blocklight ${at}`, block],
      ...this.entities.map((e): [string, string] => [`block-entities ${e.key}`, e.value]),
    ];
  }
  private shown: [Buffer, Buffer][] | null = null;
  /** Sky and block light of every section, the one under the world first. */
  levels(): [Buffer, Buffer][] {
    if (this.shown) return this.shown;
    const { sky, block, noSky, skies, blocks } = Chunk.masks(this.light), n = this.sections.length + 2, out: [Buffer, Buffer][] = [];
    for (let i = 0, s = 0, k = 0; i < n; i++) out.push([sky(i) ? skies[s++] : noSky(i) ? DARK : (null as never), block(i) ? blocks[k++] : DARK]);
    for (let i = n - 1; i >= 0; i--) out[i][0] ??= out[i + 1] ? Buffer.concat(Array.from({ length: 16 }, () => out[i + 1][0].subarray(0, 128))) : OPEN;
    return (this.shown = out);
  }
  static masks(light: Buffer) {
    const r = new Reader(light);
    const bits = () => { const w = list(r, () => BigInt.asUintN(64, r.long())); return (i: number) => ((w[i >> 6] ?? 0n) >> BigInt(i & 63)) & 1n; };
    const sky = bits(), block = bits(), noSky = bits(), noBlock = bits();
    const arrays = () => list(r, () => r.bytes(r.varint()));
    return { sky, block, noSky, noBlock, skies: arrays(), blocks: arrays() };
  }
  /** The sections a light update speaks of. */
  static sections(light: Buffer): Set<number> {
    const m = Chunk.masks(light);
    return new Set(Array.from({ length: 26 }, (_, i) => i).filter((i) => m.sky(i) || m.block(i) || m.noSky(i) || m.noBlock(i)));
  }
  relight(light: Buffer) {
    const m = Chunk.masks(light), all = this.levels();
    for (let i = 0, s = 0, k = 0; i < all.length; i++) {
      if (m.sky(i)) all[i][0] = m.skies[s++]; else if (m.noSky(i)) all[i][0] = DARK;
      if (m.block(i)) all[i][1] = m.blocks[k++]; else if (m.noBlock(i)) all[i][1] = DARK;
    }
  }
  /** The light a client ends up with, however the server chose to say it. */
  lit(): [string, string] {
    const { sky, block, noSky, skies, blocks } = Chunk.masks(this.light);
    const n = this.sections.length + 2, dark = Buffer.alloc(2048), open = Buffer.alloc(2048, 0xff);
    const a = createHash("sha1"), b = createHash("sha1");
    const held: Buffer[] = [];
    for (let i = 0, s = 0, k = 0; i < n; i++) {
      held.push(sky(i) ? skies[s++] : noSky(i) ? dark : (null as never));
      b.update(block(i) ? blocks[k++] : dark);
    }
    for (let i = n - 1; i >= 0; i--) {
      if (!held[i]) {
        const above = held[i + 1];
        held[i] = !above ? open : Buffer.concat(Array.from({ length: 16 }, () => above.subarray(0, 128)));
      }
      a.update(held[i]);
    }
    return [a.digest("hex").slice(0, 16), b.digest("hex").slice(0, 16)];
  }
}

// ---- packets -----------------------------------------------------------------------------------

export const PLAY = ("bundle_delimiter add_entity add_experience_orb animate award_stats block_changed_ack block_destruction block_entity_data "
  + "block_event block_update boss_event change_difficulty chunk_batch_finished chunk_batch_start chunks_biomes clear_titles command_suggestions "
  + "commands container_close container_set_content container_set_data container_set_slot cookie_request cooldown custom_chat_completions "
  + "custom_payload damage_event debug_sample delete_chat disconnect disguised_chat entity_event explode forget_level_chunk game_event "
  + "horse_screen_open hurt_animation initialize_border keep_alive level_chunk_with_light level_event level_particles light_update login "
  + "map_item_data merchant_offers move_entity_pos move_entity_pos_rot move_entity_rot move_vehicle open_book open_screen open_sign_editor ping "
  + "pong_response place_ghost_recipe player_abilities player_chat player_combat_end player_combat_enter player_combat_kill player_info_remove "
  + "player_info_update player_look_at player_position recipe remove_entities remove_mob_effect reset_score resource_pack_pop resource_pack_push "
  + "respawn rotate_head section_blocks_update select_advancements_tab server_data set_action_bar_text set_border_center set_border_lerp_size "
  + "set_border_size set_border_warning_delay set_border_warning_distance set_camera set_carried_item set_chunk_cache_center "
  + "set_chunk_cache_radius set_default_spawn_position set_display_objective set_entity_data set_entity_link set_entity_motion set_equipment "
  + "set_experience set_health set_objective set_passengers set_player_team set_score set_simulation_distance set_subtitle_text set_time "
  + "set_title_text set_titles_animation sound_entity sound start_configuration stop_sound store_cookie system_chat tab_list tag_query "
  + "take_item_entity teleport_entity ticking_state ticking_step transfer update_advancements update_attributes update_mob_effect "
  + "update_recipes update_tags projectile_power custom_report_details server_links").split(" ");
const CONFIG = ("cookie_request custom_payload disconnect finish_configuration keep_alive ping reset_chat registry_data resource_pack_pop "
  + "resource_pack_push store_cookie transfer update_enabled_features update_tags select_known_packs custom_report_details server_links").split(" ");

/** Bookkeeping: never facts. */
const SILENT = new Set(("bundle_delimiter chunk_batch_finished chunk_batch_start keep_alive ping "
  + "block_changed_ack forget_level_chunk set_chunk_cache_center block_destruction award_stats "
  + "container_set_data_ projectile_power player_look_at").split(" "));
/** Entity kinds a session makes by playing rather than by asking. */
const MADE = ["item", "arrow", "trident", "potion", "player", "area_effect_cloud", "falling_block", "tnt", "experience_orb", "lightning_bolt"];
const NEAR = 16;
/** Milliseconds: a tick, and how long after a click the recorded client has it written down, which may be past the check it ends. */
const TICK = 50, WRITTEN = 2;

/** `jumps` are where the replay's clock went further than the server's ticks, and by how much. `clocks` are the moments `/time` was asked: stock tells the clock once a second, so when in that second a new time is heard is
 * chance, and it is dated to its command. `guesses` takes the client's own guess at what its click did: true of a recording, where stock's silence agreed
 * with it, never of MC Hyper, which has to answer for itself. */
export type Options = { names: Names; asked: Set<string>; chunks?: boolean; join?: boolean; guesses?: boolean; clocks?: number[]; jumps?: [number, number][] };

export function observe(frames: Frame[], options: Options): Fact[] {
  const { names } = options;
  const asked = new Set([...MADE, ...options.asked]);
  const out: Fact[] = [];
  const entities = new Map<number, { name: string; kind: string; at: number[] }>();
  const nth = new Map<string, number>();
  const chunks = new Map<string, Chunk>();
  /** Every block told since its chunk came, near or not, and the ones that became facts, by chunk. */
  const told = new Map<string, number>();
  const touched = new Map<string, Set<string>>();
  let phase = "login", player = -1, here = [0, 0, 0], bottom = -64, now = 0;
  let window: { id: number; size: number } | null = null, clock: { day: number; at: number } | null = null, beat = -1;
  const named = (kind: string, id: number) => names[`${kind} ${id}`] ?? `${kind}#${id}`;
  const state = (facet: Facet, key: string, value: string) => out.push({ at: now, facet, key, value, event: false });
  const event = (facet: Facet, key: string, value = "") => out.push({ at: now, facet, key: value ? `${key} ${value}` : key, value: "", event: true });
  const who = (id: number) => (id === player ? "you" : entities.get(id)?.name);
  const near = (x: number, y: number, z: number) => Math.abs(x - here[0]) <= NEAR && Math.abs(y - here[1]) <= NEAR && Math.abs(z - here[2]) <= NEAR;
  const itemText = (r: Reader) => {
    const i = itemBytes(r);
    return i.count ? `${named("item", i.id)} x${i.count}${i.parts.length ? ` {${i.parts.join(" ")}}` : ""}` : "empty";
  };
  const slot = (id: number, i: number, text: string) => {
    if (i < 0) { emptied = -1; return state("player", "cursor", text); }
    if (id === 0) return state("player", `slot ${i}`, text);
    if (id === -2) return state("player", `slot ${i < 9 ? 36 + i : i}`, text);
    if (!window || window.id !== id) return;
    const own = window.size - 36;
    if (window.size >= 36 && i >= own) state("player", `slot ${9 + i - own}`, text);
    else state("player", `window slot ${i}`, text);
  };
  const block = (x: number, y: number, z: number, id: number) => {
    const key = `block ${x} ${y} ${z}`, area = `${x >> 4} ${z >> 4}`;
    const before = told.get(key) ?? chunks.get(area)?.block(x, y, z, bottom);
    told.set(key, id);
    if (!near(x, y, z)) return;
    if (!touched.get(area)?.has(key)) {
      // What stood there before the first change, so that a change back is no change.
      if (before !== undefined) state("world", key, String(before));
      touched.set(area, (touched.get(area) ?? new Set()).add(key));
    }
    state("world", key, String(id));
  };
  const spawn = (eid: number, kind: string, at: number[]) => {
    const n = (nth.get(kind) ?? 0) + 1;
    nth.set(kind, n);
    entities.set(eid, { name: n > 1 ? `${kind}#${n}` : kind, kind, at });
  };
  /** The sections light was told of apart from their chunk. Stock does so only for the edge of what the player sees. */
  const lit = new Set<string>();
  /** When each chunk came, by which world of the session it was in, and how long it lay open: until all eight around it had come. */
  const came = new Map<string, number>(), open = new Map<string, number>();
  let worlds = 0;
  const around = (x: number, z: number) => [-1, 0, 1].flatMap((i) => [-1, 0, 1].map((k) => `${worlds} ${x + i} ${z + k}`));
  /** Since `from`, in the server's own time. */
  const since = (from: number) => now - from - (options.jumps ?? []).reduce((n, [at, by]) => (at > from && at <= now ? n + by : n), 0);
  const arrives = (x: number, z: number) => {
    came.set(`${worlds} ${x} ${z}`, now);
    for (let i = -1; i < 2; i++) for (let k = -1; k < 2; k++) {
      const at = `${worlds} ${x + i} ${z + k}`;
      if (came.has(at) && !open.has(at) && around(x + i, z + k).every((n) => came.has(n))) open.set(at, since(came.get(at)!));
    }
  };
  const shine = (c: Chunk, only: (i: number, key: string) => boolean) => c.levels().forEach(([sky, block], i) => {
    const at = `${c.x} ${i - 1 + (bottom >> 4)} ${c.z}`;
    if (!only(i, at)) return;
    lit.add(at);
    const area = `${worlds} ${c.x} ${c.z}`, lay: [string, number] = [area, since(came.get(area)!)];
    for (const [kind, levels] of [["sky", sky], ["block", block]] as const) out.push({ at: now, facet: "light", key: `light ${kind} ${at}`, value: hash(levels), event: false, open: lay });
  });
  const leaves = (x: number, z: number) => {
    for (const at of around(x, z)) if (came.has(at)) open.set(at, Infinity);
    came.delete(`${worlds} ${x} ${z}`);
    open.delete(`${worlds} ${x} ${z}`);
  };
  /** Where a mob strolls and when it turns its head is chance, so of that only how much and how far is told, at the end and by kind. */
  const roaming = new Map<string, number>();
  const roams = (kind: string, what: string, n = 1) => roaming.set(`${kind} ${what}`, (roaming.get(`${kind} ${what}`) ?? 0) + n);
  const turned = (eid: number) => { const e = entities.get(eid); if (e) roams(e.kind, "turns"); };
  const thrown = (eid: number, v: number[]) => {
    const n = who(eid);
    if (!n) return;
    event("motion", `${n} is thrown`);
    state("motion", `${n} speed`, about(v.map((x) => x / 8000), 0.1));
  };
  const moved = (eid: number, from?: number[]) => {
    const e = entities.get(eid);
    if (e && from) {
      roams(e.kind, "moves");
      const far = `${e.kind} moves at most`, went = Math.hypot(e.at[0] - from[0], e.at[2] - from[2]);
      if (went < 8) roaming.set(far, Math.max(roaming.get(far) ?? 0, went));
    }
    if (e && e.kind !== "player") state("motion", `${e.name} at`, about(e.at, 0.25));
    if (e?.kind === "player") state("entities", `${e.name} at`, e.at.map((v) => (Math.round(v * 10) / 10).toFixed(1)).join(" "));
  };

  /** When a click said the hand was empty: so it was, unless stock puts it right before the next one. */
  let emptied = -1;
  const agreed = () => {
    if (emptied >= 0) out.push({ at: emptied, facet: "player", key: "cursor", value: "empty", event: false });
    emptied = -1;
  };
  const play = (name: string, r: Reader) => {
    switch (name) {
      case "login": {
        player = r.int();
        const hard = r.byte(), worlds = list(r, () => r.string());
        state("join", "login", `hardcore ${hard} worlds ${worlds.join(",")} ${short(r.rest())}`);
        return;
      }
      case "respawn": {
        const kind = r.varint(), world = r.string();
        chunks.clear();
        worlds++;
        beat = -1;
        told.clear();
        touched.clear();
        entities.clear();
        bottom = world === "minecraft:overworld" ? -64 : 0;
        r.long();
        state("player", "dimension", `${world} ${kind} mode ${r.byte()}`);
        return;
      }
      case "level_chunk_with_light": {
        const x = r.int(), z = r.int(), area = `${x} ${z}`;
        const c = new Chunk(r.data, x, z, r);
        chunks.set(area, c);
        arrives(x, z);
        shine(c, (_, at) => lit.has(at));
        for (const key of told.keys()) { const [, bx, , bz] = key.split(" "); if (Number(bx) >> 4 === x && Number(bz) >> 4 === z) told.delete(key); }
        for (const key of touched.get(area) ?? []) {
          const [, bx, by, bz] = key.split(" ").map(Number);
          state("world", key, String(c.block(bx, by, bz, bottom)));
        }
        if (options.chunks) for (const [key, value] of c.facts()) state("chunks", key, value);
        return;
      }
      case "add_entity": {
        const eid = r.varint();
        r.bytes(16);
        const kind = named("entity", r.varint());
        spawn(eid, kind, [r.double(), r.double(), r.double()]);
        // A mob nobody asked for is still told of; what it goes on to do is its own affair.
        if (!asked.has(kind)) { nth.set(kind, nth.get(kind)! - 1); entities.delete(eid); return event("entities", "spawned", kind); }
        const e = entities.get(eid)!;
        if (near(...(e.at as [number, number, number]))) { event("entities", "spawned", kind); if (e.name !== kind) event("entities", "spawned", e.name); }
        moved(eid);
        r.bytes(3); r.varint();
        const speed = [r.short(), r.short(), r.short()];
        if (speed.some(Boolean)) thrown(eid, speed);
        return;
      }
      case "add_experience_orb": {
        spawn(r.varint(), "experience_orb", [r.double(), r.double(), r.double()]);
        event("entities", "spawned", "experience_orb");
        return;
      }
      case "move_entity_pos": case "move_entity_pos_rot": {
        const eid = r.varint(), e = entities.get(eid), from = e?.at;
        if (e) e.at = e.at.map((v) => (Math.round(v * 4096) + r.short()) / 4096);
        return moved(eid, from);
      }
      case "move_entity_rot": case "rotate_head": return turned(r.varint());
      case "set_entity_motion": return thrown(r.varint(), [r.short(), r.short(), r.short()]);
      case "set_time": {
        const turn = Number(r.long() % 20n), day = Number(r.long());
        // A world is told of its clock as it is entered, and from then on every twentieth tick.
        if (beat >= 0 && turn !== beat) event("time", "the clock is told out of turn");
        beat = beat === -1 ? -2 : turn;
        // Below nothing the sun stands still.
        state("time", "the sun", day < 0 ? "stands" : "moves");
        const due = clock && clock.day + (day < 0 || clock.day < 0 ? 0 : (now - clock.at) / 50), set = due !== null && Math.abs(day - due) > 60;
        clock = { day, at: now };
        // Told once a second, so up to that late.
        const by = options.clocks?.findLast((c) => c <= now && now - c <= 1000 + TICK * 2);
        if (set) out.push({ at: by ?? now, facet: "time", key: "the clock is set to", value: about([Math.abs(day)], 21, 40), event: false });
        return;
      }
      case "light_update": {
        const x = r.varint(), z = r.varint(), area = `${x} ${z}`, c = chunks.get(area);
        if (!c) return;
        const update = r.rest(), told = Chunk.sections(update);
        // What it held before is said first, so that light put back is no change.
        shine(c, (i, at) => told.has(i) && !lit.has(at));
        c.relight(update);
        return shine(c, (i) => told.has(i));
      }
      case "teleport_entity": {
        const eid = r.varint(), e = entities.get(eid), from = e?.at;
        if (e) e.at = [r.double(), r.double(), r.double()];
        return moved(eid, from);
      }
      case "remove_entities": {
        for (const id of list(r, () => r.varint())) {
          const name = who(id);
          if (name) event("entities", "gone", entities.get(id)?.kind ?? name);
          entities.delete(id);
        }
        return;
      }
      case "animate": { const n = who(r.varint()); if (n) event("entities", `${n} animates`, String(r.byte())); return; }
      case "entity_event": { const n = who(r.int()); if (n) event("entities", `${n} event`, String(r.byte())); return; }
      case "hurt_animation": { const n = who(r.varint()); if (n) event("entities", `${n} is hurt`); return; }
      case "damage_event": {
        const n = who(r.varint()), type = named("damage", r.varint()), cause = r.varint();
        if (n) event("entities", `${n} damaged`, `${type}${cause ? ` by ${who(cause - 1) ?? "something"}` : ""}`);
        return;
      }
      case "take_item_entity": { const e = entities.get(r.varint()), by = who(r.varint()); if (e && by) event("entities", `${by} takes`, `${e.kind} x${r.varint()}`); return; }
      case "set_equipment": {
        const n = who(r.varint());
        if (!n) return;
        for (let more = true; more;) { const s = r.byte(); more = (s & 128) !== 0; state("entities", `${n} wears ${s & 127}`, itemText(r)); }
        return;
      }
      case "set_passengers": { const n = who(r.varint()); if (n) state("entities", `${n} carries`, list(r, () => who(r.varint()) ?? "something").join(",") || "nobody"); return; }
      case "set_entity_link": { const n = who(r.int()); if (n) state("entities", `${n} is led by`, who(r.int()) ?? "nobody"); return; }
      case "update_attributes": {
        const n = who(r.varint());
        if (!n) return;
        list(r, () => {
          const id = r.varint(), base = r.double();
          const mods = list(r, () => `${r.string()} ${r.double()} ${r.byte()}`).sort();
          state("entities", `${n} attribute ${id}`, `${base.toFixed(4)} ${mods.join(";")}`);
        });
        return;
      }
      case "set_entity_data": {
        const eid = r.varint(), n = who(eid);
        if (!n) return;
        for (;;) {
          const i = r.byte();
          if (i === 0xff) return;
          const type = r.varint(), key = `${n} data ${i}`;
          if (i === 1) r.varint(); // breath counts by the tick
          else if (type === 0 || type === 8) state("entities", key, String(r.byte()));
          else if ([1, 12, 14, 15, 20, 21, 22, 23, 24, 26, 27, 28].includes(type)) state("entities", key, String(r.varint()));
          else if (type === 2) r.varlong();
          else if (type === 3) state("entities", key, r.float().toFixed(2));
          else if (type === 4) state("entities", key, r.string());
          else if (type === 5) state("entities", key, words(networkNbt(r)));
          else if (type === 6) state("entities", key, r.byte() ? words(networkNbt(r)) : "none");
          else if (type === 7) state("entities", key, itemText(r));
          else if (type === 9 || type === 29) r.bytes(12);
          else if (type === 10) state("entities", key, r.position().join(" "));
          else if (type === 11) state("entities", key, r.byte() ? r.position().join(" ") : "none");
          else if (type === 13) state("entities", key, r.byte() ? (r.bytes(16), "someone") : "nobody");
          else if (type === 18) {
            // The swirls of its effects. Stock lists them as a map keyed by memory address does: in no order.
            const from = r.at, swirls: string[] = [];
            for (let n = r.varint(); n > 0; n--) {
              if (r.varint() !== ENTITY_EFFECT) { r.at = from; return state("entities", key, `type 18 ${short(r.rest())}`); }
              swirls.push(r.bytes(4).toString("hex"));
            }
            state("entities", key, `swirls ${swirls.sort().join(" ")}`);
          }
          else if (type === 16) state("entities", key, canon(networkNbt(r)));
          else if (type === 19) state("entities", key, `${r.varint()} ${r.varint()} ${r.varint()}`);
          else if (type === 30) r.bytes(16);
          else return state("entities", key, `type ${type} ${short(r.rest())}`);
        }
      }
      case "block_update": { const [x, y, z] = r.position(); return block(x, y, z, r.varint()); }
      case "section_blocks_update": {
        const v = r.long();
        const [sx, sz, sy] = [BigInt.asIntN(22, v >> 42n), BigInt.asIntN(22, v >> 20n), BigInt.asIntN(20, v)].map((n) => Number(n) * 16);
        list(r, () => {
          const c = r.varlong(), local = Number(c & 4095n);
          block(sx + (local >> 8), sy + (local & 15), sz + ((local >> 4) & 15), Number(c >> 12n));
        });
        return;
      }
      case "block_entity_data": {
        const [x, y, z] = r.position();
        if (near(x, y, z)) state("world", `block entity ${x} ${y} ${z}`, `${r.varint()} ${canon(networkNbt(r))}`);
        return;
      }
      case "block_event": { const [x, y, z] = r.position(); if (near(x, y, z)) event("world", `block event ${x} ${y} ${z}`, `${r.byte()} ${r.byte()} ${r.varint()}`); return; }
      case "explode": { const at = [r.double(), r.double(), r.double()].map((v) => v.toFixed(0)); event("world", "explosion", `${at.join(" ")} power ${r.float()}`); return; }
      case "level_event": {
        const id = r.int(), [x, y, z] = r.position();
        if (near(x, y, z)) event("effects", `level event ${id}`, `${x} ${y} ${z} ${r.int()}`);
        return;
      }
      case "sound": case "sound_entity": {
        const id = r.varint(), what = id === 0 ? (() => { const s = r.string(); optional(r, () => r.float()); return s; })() : named("sound", id - 1);
        const source = r.varint();
        const from: number[] = [];
        if (name === "sound") { from.push(r.int() / 8, r.int() / 8, r.int() / 8); if (!near(...(from as [number, number, number]))) return; }
        else if (!who(r.varint())) return;
        // An animal speaks up when it likes.
        if (what.endsWith(".ambient")) return;
        if (what.endsWith(".step")) return roams(what.replace(/^entity\./, "").replace(/\.step$/, ""), "steps heard");
        event("effects", "sound", `${what} ${source}`);
        state("effects", `sound ${what} ${source} volume and pitch`, about([r.float(), r.float()], 0.02));
        if (from.length) state("effects", `sound ${what} ${source} from`, about(from, 0.5));
        return;
      }
      case "level_particles": {
        r.byte();
        const at = [r.double(), r.double(), r.double()] as [number, number, number];
        const spread = [r.float(), r.float(), r.float(), r.float()], count = r.int();
        if (!near(...at)) return;
        const kind = r.varint();
        event("effects", "particles", String(kind));
        state("effects", `particles ${kind} at`, about(at, 0.5));
        state("effects", `particles ${kind} count and spread`, about([count, ...spread], 0.02));
        return;
      }
      case "player_position": {
        const at = [r.double(), r.double(), r.double()];
        r.bytes(8);
        const flags = r.byte();
        here = at.map((v, i) => (flags & (1 << i) ? here[i] + v : v));
        state("player", "put at", here.map((v) => (Math.round(v * 10) / 10).toFixed(1)).join(" "));
        return;
      }
      case "set_health": {
        state("player", "health", r.float().toFixed(1));
        state("player", "food", String(r.varint()));
        return;
      }
      case "set_experience": { const bar = r.float(), level = r.varint(); state("player", "experience", `level ${level} total ${r.varint()} bar ${bar.toFixed(2)}`); return; }
      case "update_mob_effect": {
        const n = who(r.varint()), effect = named("effect", r.varint());
        if (n) state(n === "you" ? "player" : "entities", `${n} effect ${effect}`, String(r.varint()));
        return;
      }
      case "remove_mob_effect": { const n = who(r.varint()); if (n) state(n === "you" ? "player" : "entities", `${n} effect ${named("effect", r.varint())}`, "none"); return; }
      case "open_screen": {
        window = { id: r.varint(), size: -1 };
        event("player", "window opens", `${named("menu", r.varint())} "${words(networkNbt(r))}"`);
        return;
      }
      case "container_close": window = null; return event("player", "window closed");
      case "container_set_content": {
        const id = r.byte();
        r.varint();
        const n = r.varint();
        if (window && id === window.id) window.size = n;
        for (let i = 0; i < n; i++) slot(id, i, itemText(r));
        emptied = -1;
        state("player", "cursor", itemText(r));
        return;
      }
      case "container_set_slot": { const id = r.sbyte(); r.varint(); const i = r.short(); return slot(id, i, itemText(r)); }
      case "container_set_data": {
        const id = r.byte(), k = r.short(), v = r.short();
        // Burning and cooking count by the tick; the window's other numbers stand still.
        if (window?.id === id) state("player", `window number ${k}`, window.size === 39 && (k === 0 || k === 2) ? (v > 0 ? "running" : "0") : String(v));
        return;
      }
      case "system_chat": { const said = words(networkNbt(r)); return event("player", r.byte() ? "above the hotbar" : "chat", said); }
      case "player_chat": { r.bytes(16); r.varint(); optional(r, () => r.bytes(256)); return event("player", "says", r.string()); }
      case "disguised_chat": return event("player", "says", words(networkNbt(r)));
      case "player_combat_kill": r.varint(); return event("player", "dies", words(networkNbt(r)));
      case "player_info_update": {
        const actions = r.byte();
        list(r, () => {
          r.bytes(16);
          if (!(actions & 1)) return;
          event("player", "listed", r.string());
        });
        return;
      }
      case "game_event": {
        const kind = r.byte(), v = r.float();
        // Rain and thunder fade in by hundredths.
        if (kind !== 7 && kind !== 8) event("player", "game event", `${kind} ${v}`);
        return;
      }
      case "cooldown": return event("player", "cooldown", `${named("item", r.varint())} ${r.varint()}`);
      case "set_carried_item": return state("player", "held", String(r.byte()));
      case "merchant_offers": {
        r.varint();
        const cost = () => { const id = r.varint(), n = r.varint(); list(r, () => component(r, r.varint())); return `${named("item", id)} x${n}`; };
        const offers = list(r, () => {
          const first = cost(), result = itemText(r), second = r.byte() ? ` and ${cost()}` : "", out = r.byte();
          return `${first}${second} for ${result}${out ? " sold out" : ""}, used ${r.int()} of ${r.int()}, xp ${r.int()}, special ${r.int()} x${r.float().toFixed(3)}, demand ${r.int()}`;
        });
        event("player", "offers", String(offers.length));
        offers.forEach((o, i) => state("player", `offer ${i + 1}`, o));
        return state("player", "trader", `level ${r.varint()} xp ${r.varint()} progress ${r.byte()} restocks ${r.byte()}`);
      }
      case "update_tags": for (const [k, v] of tags(r)) state("join", `tags ${k}`, v); return;
      case "update_recipes": return state("join", "recipes", short(r.rest()));
      case "commands": return state("join", "commands", short(r.rest()));
      default: {
        const text = short(r.rest());
        if (now <= joined + 1500 || name === "update_advancements" || name === "recipe") state("join", name.replaceAll("_", "-"), text);
        else event("player", name.replaceAll("_", " "), text);
      }
    }
  };

  function tags(r: Reader): [string, string][] {
    return list(r, () => {
      const registry = r.string();
      const sets = list(r, () => `${r.string()}=${list(r, () => r.varint()).sort((a, b) => a - b).join(",")}`).sort();
      return [registry.replace("minecraft:", ""), hash(sets.join("\n"))] as [string, string];
    });
  }

  let joined = Infinity;
  for (const f of frames) {
    now = f.at;
    const r = new Reader(f.data);
    if (f.from === "client") {
      if (phase !== "play") continue;
      const id = r.varint();
      try {
        if (id === 0x1a || id === 0x1b) here = [r.double(), r.double(), r.double()];
        else if (id === 0x0f) { agreed(); window = null; }
        else if (id === 0x0e && options.guesses) {
          agreed();
          // The client shows its own guess at once; stock says nothing when it agrees.
          const w = r.byte();
          r.varint(); r.short(); r.byte(); r.varint();
          const guesses = list(r, () => [r.short(), itemText(r)] as const);
          const cursor = itemText(r);
          for (const [i, text] of guesses) slot(w, i, text);
          if (guesses.length || cursor !== "empty") state("player", "cursor", cursor); else emptied = now - WRITTEN;
        }
      } catch { /* a click on an item this cannot read: the server's answer still counts */ }
      continue;
    }
    const id = r.varint();
    if (phase === "login") {
      if (id === 2) phase = "config";
      else if (id === 0) event("join", "refused at login");
      continue;
    }
    if (phase === "config") {
      const name = CONFIG[id] ?? `0x${id.toString(16)}`;
      if (name === "finish_configuration") { phase = "play"; joined = now; }
      else if (name === "registry_data") { const k = r.string().replace("minecraft:", ""); state("join", `registry ${k}`, short(r.rest())); }
      else if (name === "update_tags") for (const [k, v] of tags(r)) state("join", `tags ${k}`, v);
      else if (name !== "keep_alive" && name !== "ping") state("join", `configuration ${name.replaceAll("_", "-")}`, short(r.rest()));
      continue;
    }
    const name = PLAY[id] ?? `0x${id.toString(16)}`;
    if (name === "forget_level_chunk") { const z = r.int(); leaves(r.int(), z); }
    if (SILENT.has(name)) continue;
    try {
      play(name, r);
    } catch (e) {
      event("player", `unreadable ${name}`, String((e as Error).message));
    }
  }
  agreed();
  for (const at of came.keys()) state("light", `open ${at}`, String(open.get(at) ?? Infinity));
  for (const [k, n] of roaming) state("roaming", k, n.toFixed(3));
  if (!options.join) return out.filter((f) => f.facet !== "join");
  return out;
}

// ---- the saved world ---------------------------------------------------------------------------

function* regionChunks(dir: string): Generator<{ [k: string]: Nbt }> {
  if (!existsSync(dir)) return;
  for (const name of readdirSync(dir).filter((n) => n.endsWith(".mca")).sort()) {
    const [, rx, rz] = name.split(".").map(Number);
    if (rx < -1 || rx > 0 || rz < -1 || rz > 0) continue;
    const file = readFileSync(join(dir, name));
    for (let i = 0; i < 1024 && file.length >= 8192; i++) {
      const x = rx * 32 + (i & 31), z = rz * 32 + (i >> 5), at = file.readUIntBE(i * 4, 3) * 4096;
      if (!at || x < -2 || x > 1 || z < -1 || z > 1) continue;
      const body = file.subarray(at + 5, at + 4 + file.readUInt32BE(at));
      yield fileNbt(file[at + 4] === 2 ? inflateSync(body) : file[at + 4] === 1 ? gunzipSync(body) : body);
    }
  }
}

/** What a stopped server left on disk around the stage: blocks, what they hold, who lies about, the player. */
export function saved(world: string): { [key: string]: string } {
  const out: { [key: string]: string } = {};
  for (const c of regionChunks(join(world, "region"))) {
    for (const s of (c.sections ?? []) as { [k: string]: Nbt }[]) {
      if ((s.Y as number) !== 9) continue; // the stage: y 144 to 159
      const states = s.block_states as { palette: Nbt[]; data?: string[] };
      const palette = states.palette.map(canon), bits = Math.max(4, Math.ceil(Math.log2(palette.length))), per = Math.floor(64 / bits);
      for (let i = 0; i < 4096; i++) {
        const v = states.data ? Number((BigInt.asUintN(64, BigInt(states.data[Math.floor(i / per)])) >> BigInt((i % per) * bits)) & ((1n << BigInt(bits)) - 1n)) : 0;
        if (palette[v] === '{Name:"minecraft:air"}') continue;
        out[`saved-blocks ${(c.xPos as number) * 16 + (i & 15)} ${144 + (i >> 8)} ${(c.zPos as number) * 16 + ((i >> 4) & 15)}`] = palette[v];
      }
    }
    for (const e of (c.block_entities ?? []) as { [k: string]: Nbt }[]) {
      if ((e.y as number) < 144 || (e.y as number) > 159) continue;
      const { x, y, z, keepPacked, ...rest } = e;
      out[`saved-block-entities ${x} ${y} ${z}`] = canon(rest);
    }
  }
  const players = join(world, "playerdata");
  for (const name of existsSync(players) ? readdirSync(players).filter((n) => n.endsWith(".dat")).sort() : []) {
    const tag = fileNbt(readFileSync(join(players, name)));
    for (const [k, v] of Object.entries(tag)) {
      if (k === "UUID" || k === "Motion") continue;
      out[`saved-player ${k}`] = k === "Pos" ? (v as number[]).map((n) => n.toFixed(1)).join(" ") : k === "attributes" ? unordered(canon(v)) : canon(v);
    }
  }
  return out;
}
