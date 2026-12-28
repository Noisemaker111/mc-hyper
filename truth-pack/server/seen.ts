// What a session showed the player, as facts, for any release and any loader: facts.ts reads 1.21.1's own
// packets closely, this reads whatever layout the pack keeps for the client's version. Things go by their
// names, so that two releases can be set side by side. With `plain` only what every release shares is said:
// a block's name and not its properties, an item and how many, no tags and no entity data.
import { Reader, canon, words, type Fact, type Facet, type Frame, type Nbt } from "./facts.ts";
import type { State, Version } from "./wire.ts";

/** Names a modded server gave its own blocks (by state) and items, learned when the script asked for them. */
export type Learned = { blocks: Record<number, string>; items: Record<number, string> };
export type SeenOptions = { plain?: boolean; learned?: Learned };

/** The ground every script plays on: chunk 0 0, and the heights things are put at. */
export const STAGE = { floor: 99, top: 112 };

const SILENT = /^(keep_alive|ping|chunk_batch_|bundle_delimiter|update_time|update_light|entity_velocity|entity_head_rotation|entity_look|entity_move|rel_entity_move|sync_entity|entity_teleport|statistics|acknowledge_player_digging|transaction|update_view|unload_chunk|world_particles|spawn_position|declare_commands|tags|declare_recipes|recipe|unlock_recipes|advancements|player_info|player_remove|custom_payload|craft_progress_bar|block_break_animation|difficulty|abilities|server_data|entity_update_attributes|set_ticking|step_tick|simulation_distance|initialize_world_border|tab_complete|feature_flags|map|swing_animation|world_border)/;
/** Pushes of packet names whose meaning moved between releases onto one. */
const text = (v: any): string => untimed(told(v));
/** CoreProtect says how long ago a block was placed and how long its own machine took to look: both are the clock's. */
const untimed = (line: string) => line.replace(/(Time taken: )[0-9.]+( seconds)/g, "$1?$2").replace(/[0-9.]+(\/[mhd] ago)/g, "?$1");
const told = (v: any): string => {
  if (v === undefined || v === null) return "";
  if (typeof v !== "string") return words(v as Nbt);
  try { return words(JSON.parse(v)); } catch { return v; }
};
const bare = (name: string) => name.replace(/^minecraft:/, "");
const json = (v: any): string => canon(JSON.parse(JSON.stringify(v ?? "", (_, x) => typeof x === "bigint" ? `${x}L` : x?.type === "Buffer" ? Buffer.from(x.data).toString("hex") : x)));

export function observeAny(frames: Frame[], v: Version, options: SeenOptions): Fact[] {
  const { plain, learned } = options, pv = v.protocol, out: Fact[] = [];
  const entities = new Map<number, { name: string; kind: string }>(), nth = new Map<string, number>();
  let state: State = "handshaking", player = -1, now = 0, window: { id: number; size: number } | null = null;
  let split: Buffer[] = [];
  // A vine whose next part is gone becomes a tip of an age the game rolls (GrowingPlantBodyBlock.updateShape): of these the block is told, not its state.
  const broken = (state: number) => { const b = v.data.blocks.find((b) => state >= b[1] && state <= b[2]); return b && /^(minecraft:)?(weeping_vines|twisting_vines|cave_vines|kelp)$/.test(b[0]) ? bare(b[0]) : String(state); };
  const say = (facet: Facet, key: string, value: string) => out.push({ at: now, facet, key, value, event: false });
  const event = (facet: Facet, key: string, value = "") => out.push({ at: now, facet, key: value ? `${key} ${value}` : key, value: "", event: true });
  const who = (id: number) => (id === player ? "you" : entities.get(id)?.name);
  const near = (at: { x: number; y: number; z: number }) => at.x >= -2 && at.x < 18 && at.z >= -2 && at.z < 18 && at.y >= STAGE.floor && at.y <= STAGE.top;
  const blockName = (id: number) => learned?.blocks[id] ?? v.block(id, plain);
  const item = (i: any): string => {
    const id = i?.itemId ?? i?.blockId, count = i?.itemCount;
    if (id === undefined || id < 0 || i.present === false || !count) return "empty";
    const name = `${learned?.items[id] ?? v.data.items[id] ?? `item ${id}`} x${count}`;
    if (plain) return name;
    const more = [i.itemDamage ? `:${i.itemDamage}` : "", i.nbtData ? json(i.nbtData) : "", ...(i.components ?? []).map((c: any) => `${c.type}=${json(c.data)}`).sort(), ...(i.removeComponents ?? []).map((c: any) => `-${c.type}`)].filter(Boolean);
    return more.length ? `${name} {${more.join(" ")}}` : name;
  };
  const slot = (id: number, i: number, it: any) => {
    if (i < 0) return say("player", "cursor", item(it));
    if (id === 0) return say("player", `slot ${i}`, item(it));
    if (id === -2 || id === 254) return say("player", `slot ${i < 9 ? 36 + i : i}`, item(it));
    if (window?.id !== id || window.size < 0) return;
    const own = window.size - 36;
    say("player", own >= 0 && i >= own ? `slot ${9 + i - own}` : `window slot ${i}`, item(it));
  };
  const told = new Set<string>();
  // Some releases' lists of sounds count from one; packets count from nothing.
  const sounds = 0 in v.data.sounds ? v.data.sounds : Object.fromEntries(Object.entries(v.data.sounds).map(([k, n]) => [Number(k) - 1, n]));
  /** The first told of a place is what stood there before: in a chunk, or air where the chunk had nothing. */
  const stood = (at: string, id: number) => { told.add(at); say("world", `block ${at}`, blockName(id)); };
  const block = (at: { x: number; y: number; z: number }, id: number) => {
    if (!near(at)) return;
    const key = `${at.x} ${at.y} ${at.z}`;
    if (!told.has(key)) stood(key, 0);
    stood(key, id);
  };
  const spawn = (id: number, called: string, at: { x: number; y: number; z: number }) => {
    // 1.8 calls a cave spider CaveSpider.
    const kind = called.replace(/([a-z])([A-Z])/g, "$1_$2").toLowerCase().replaceAll(" ", "_");
    // Before 1.9 places are told in 32nds of a block.
    const scale = pv < 107 ? 32 : 1;
    if (!near({ x: at.x / scale, y: Math.max(STAGE.floor, at.y / scale), z: at.z / scale })) return;
    const n = (nth.get(kind) ?? 0) + 1;
    nth.set(kind, n);
    entities.set(id, { name: n > 1 ? `${kind}#${n}` : kind, kind });
    event("entities", "spawned", kind);
  };

  const play = (name: string, p: any) => {
    switch (name) {
      case "login": player = p.entityId; return say("player", "mode", String(p.worldState?.gamemode ?? p.gameMode & 7));
      case "respawn": entities.clear(); return say("player", "dimension", bare(String(p.worldState?.name ?? p.worldName ?? p.dimension)));
      case "map_chunk": if (p.x === 0 && p.z === 0) for (const [at, id] of stage(p, pv)) stood(at, id); return;
      case "map_chunk_bulk": {
        // 1.8 sends the chunks of a join in one packet, each with its lights and biomes behind its blocks.
        let from = 0;
        for (const c of p.meta) {
          const size = c.bitMap.toString(2).replaceAll("0", "").length * (8192 + 2048 + (p.skyLightSent ? 2048 : 0)) + 256;
          if (c.x === 0 && c.z === 0) for (const [at, id] of stage({ bitMap: c.bitMap, chunkData: p.data.subarray(from, from + size) }, pv)) stood(at, id);
          from += size;
        }
        return;
      }
      case "block_change": return block(p.location, p.type);
      case "multi_block_change":
        for (const r of p.records) {
          if (p.chunkCoordinates) { const n = BigInt.asUintN(64, BigInt(r)), c = p.chunkCoordinates, low = Number(n & 4095n); block({ x: c.x * 16 + (low >> 8), y: c.y * 16 + (low & 15), z: c.z * 16 + ((low >> 4) & 15) }, Number(n >> 12n)); }
          else block({ x: p.chunkX * 16 + (r.horizontalPos >> 4), y: r.y, z: p.chunkZ * 16 + (r.horizontalPos & 15) }, r.blockId);
        }
        return;
      case "tile_entity_data": if (near(p.location) && !plain) say("world", `block entity ${p.location.x} ${p.location.y} ${p.location.z}`, json(p.nbtData)); return;
      case "block_action": if (near(p.location)) event("world", `block event ${p.location.x} ${p.location.y} ${p.location.z}`, `${p.byte1} ${p.byte2}`); return;
      case "spawn_entity": {
        // Up to 1.13 objects are numbered apart from mobs.
        const kind = (pv < 477 ? v.data.objects : v.data.entities)[p.type] ?? learned?.items[-1 - p.type] ?? `entity ${p.type}`;
        return spawn(p.entityId, kind, p);
      }
      case "spawn_entity_living": return spawn(p.entityId, v.data.entities[p.type] ?? `entity ${p.type}`, p);
      case "named_entity_spawn": return spawn(p.entityId, "player", p);
      case "spawn_entity_experience_orb": return spawn(p.entityId, "experience_orb", p);
      case "entity_destroy": for (const id of p.entityIds ?? [p.entityId]) { const e = entities.get(id); if (e) event("entities", "gone", e.kind); entities.delete(id); } return;
      case "entity_status": { const n = who(p.entityId); if (n) event("entities", `${n} event`, String(p.entityStatus)); return; }
      case "hurt_animation": { const n = who(p.entityId); if (n) event("entities", `${n} is hurt`); return; }
      case "animation": { const n = who(p.entityId); if (n) event("entities", `${n} animates`, String(p.animation)); return; }
      case "collect": { const e = entities.get(p.collectedEntityId), by = who(p.collectorEntityId); if (e && by) event("entities", `${by} takes`, e.kind); return; }
      case "entity_equipment": { const n = who(p.entityId); if (n) for (const e of p.equipments ?? [p]) say("entities", `${n} wears ${e.slot}`, item(e.item)); return; }
      case "set_passengers": { const n = who(p.entityId); if (n) say("entities", `${n} carries`, p.passengers.map((id: number) => who(id) ?? "something").join(",") || "nobody"); return; }
      case "entity_metadata": {
        const n = who(p.entityId);
        // Key 1 is breath, which counts by the tick.
        if (n && !plain) for (const m of p.metadata) if (m.key !== 1) say("entities", `${n} data ${m.key}`, m.type !== undefined && m.value?.itemId !== undefined ? item(m.value) : json(m.value).slice(0, 200));
        return;
      }
      case "entity_effect": case "remove_entity_effect": {
        const n = who(p.entityId);
        if (n) say(n === "you" ? "player" : "entities", `${n} effect ${v.data.effects[p.effectId] ?? p.effectId}`, name === "entity_effect" ? String(p.amplifier) : "none");
        return;
      }
      case "set_slot": return slot(p.windowId, p.slot, p.item);
      case "set_player_inventory": return slot(-2, p.slotId, p.contents);
      case "set_cursor_item": return slot(0, -1, p.contents);
      case "window_items":
        if (window?.id === p.windowId) window!.size = p.items.length;
        p.items.forEach((it: any, i: number) => slot(p.windowId, i, it));
        if (p.carriedItem) slot(0, -1, p.carriedItem);
        return;
      case "open_window": window = { id: p.windowId, size: -1 }; return event("player", "window opens", `"${text(p.windowTitle)}"`);
      case "close_window": window = null; return event("player", "window closed");
      case "update_health": say("player", "health", p.health.toFixed(1)); return say("player", "food", String(p.food));
      case "experience": return say("player", "experience", `level ${p.level} bar ${p.experienceBar.toFixed(2)}`);
      case "held_item_slot": return say("player", "held", String(p.slot));
      case "position": return;
      case "chat": return event("player", p.position === 2 ? "above the hotbar" : "chat", text(p.message));
      case "system_chat": return event("player", (p.isActionBar ?? p.type === 2) ? "above the hotbar" : "chat", text(p.content));
      case "player_chat": return event("player", "says", p.plainMessage ?? text(p.unsignedContent ?? p.unsignedChatContent));
      case "profileless_chat": return event("player", "says", text(p.message));
      case "title": return void (p.text !== undefined && event("player", ["title", "subtitle", pv < 315 ? "times" : "above the hotbar"][p.action] ?? "title", text(p.text)));
      case "set_title_text": return event("player", "title", text(p.text));
      case "set_title_subtitle": return event("player", "subtitle", text(p.text));
      case "action_bar": return event("player", "above the hotbar", text(p.text));
      case "set_title_time": return;
      case "playerlist_header": return say("player", "list header", `${text(p.header)} / ${text(p.footer)}`);
      case "boss_bar": if (p.title !== undefined) say("player", "boss bar", text(p.title)); if (p.health !== undefined) say("player", "boss bar fill", p.health.toFixed(2)); if (p.action === 1) say("player", "boss bar", "none"); return;
      case "scoreboard_objective": return say("player", `objective ${p.name}`, p.action === 1 ? "none" : text(p.displayText));
      case "scoreboard_score": return say("player", `score ${p.itemName} in ${p.scoreName}`, String(p.value ?? "none"));
      case "scoreboard_display_objective": return say("player", `shown at ${p.position}`, p.name);
      case "game_state_change": if (!String(p.reason).includes("level_change")) event("player", "game event", `${p.reason} ${p.gameMode}`); return;
      case "sound_effect": case "entity_sound_effect": case "named_sound_effect": {
        const id = p.sound?.soundId ?? p.soundId, called = p.soundName ?? p.sound?.data?.soundName ?? sounds[id] ?? `sound ${id}`;
        if (name === "entity_sound_effect" ? !who(p.entityId) : !near({ x: p.x / 8, y: p.y / 8, z: p.z / 8 })) return;
        // An animal speaks up when it likes, and walks where it likes.
        if (!/ambient|\.say$|\.step$|\.idle$/.test(called)) event("effects", "sound", bare(called));
        return;
      }
      case "world_event": if (near(p.location)) event("effects", `level event ${p.effectId}`, plain ? "" : p.effectId === 2001 ? broken(p.data) : String(p.data)); return;
      case "explosion": return event("world", "explosion");
      case "death_combat_event": return event("player", "dies", text(p.message));
      case "combat_event": if (p.event === 2) event("player", "dies", text(p.message)); return;
      case "open_book": return event("player", "opens a book");
      case "open_sign_entity": return event("player", "edits a sign");
      case "kick_disconnect": return event("player", "thrown out", text(p.reason));
      case "set_cooldown": return event("player", "cooldown", `${p.cooldownGroup ?? v.data.items[p.itemID]} ${p.cooldownTicks}`);
      case "trade_list": return event("player", "offers", String(p.trades?.length));
    }
    if (!SILENT.test(name) && !plain) event("player", name.replaceAll("_", " "));
  };

  for (const f of frames) {
    now = f.at;
    const r = new Reader(f.data), id = r.varint();
    if (f.from === "client") {
      if (state === "handshaking") state = "login";
      else if (state === "play" && v.name("play", "toServer", id) === "close_window") window = null;
      continue;
    }
    if (state === "handshaking") state = "login";
    const name = v.name(state, "toClient", id) ?? `packet ${id}`;
    if (state === "login") {
      if (name === "success") state = pv >= 764 ? "configuration" : "play";
      else if (name === "disconnect") event("player", "thrown out");
      continue;
    }
    // NeoForge cuts long packets into pieces.
    if (name === "custom_payload" && f.data.includes("neoforge:split")) {
      r.string();
      const part = r.bytes(r.varint());
      if (part[0] === 1) split = [];
      split.push(part.subarray(1));
      if (part[0] !== 2) continue;
      const whole = Buffer.concat(split), w = new Reader(whole), inner = v.name(state, "toClient", w.varint());
      if (inner && state === "play" && !SILENT.test(inner)) try { play(inner, v.read(state, "toClient", inner, whole.subarray(w.at))); } catch { event("player", `unreadable ${inner}`); }
      continue;
    }
    if (state === "configuration") {
      if (name === "finish_configuration") state = "play";
      else if (name === "disconnect") event("player", "thrown out");
      continue;
    }
    if (name === "start_configuration") { state = "configuration"; continue; }
    if (SILENT.test(name)) continue;
    // A modded item may carry what no layout here names: the packet still came.
    let p: any;
    try { p = v.read("play", "toClient", name, f.data.subarray(r.at)); } catch { if (!plain) event("player", `carries what mods added: ${name}`); continue; }
    play(name, p);
  }
  return out;
}

/** The stage's blocks in a whole chunk, air left out: `x y z` and the state. */
function* stage(p: any, pv: number): Generator<[string, number]> {
  const r = new Reader(p.chunkData), masks = typeof p.bitMap === "number" ? p.bitMap : null, bottom = pv >= 757 ? -4 : 0, last = STAGE.top >> 4;
  const count = pv >= 757 ? 24 : 16;
  if (pv < 107) {
    let k = 0;
    for (let s = 0; s < 16; s++) {
      if (!((masks! >> s) & 1)) continue;
      const base = k++ * 8192;
      if (s < STAGE.floor >> 4 || s > last) continue;
      for (let i = 0; i < 4096; i++) yield* one(s, i, p.chunkData.readUInt16LE(base + i * 2));
    }
    return;
  }
  for (let n = 0; n < count; n++) {
    const s = n + bottom;
    if (s > last) return;
    if (masks !== null && !((masks >> n) & 1)) continue;
    if (pv >= 477) r.short();
    // How much of it is wet, told apart from how much is there.
    if (pv >= 775) r.short();
    const blocks = container(r, 8);
    if (s >= STAGE.floor >> 4) for (let i = 0; i < 4096; i++) yield* one(s, i, blocks(i));
    if (pv >= 757) container(r, 3);
    else if (pv < 477) r.bytes(4096);
  }
  function* one(s: number, i: number, id: number): Generator<[string, number]> {
    const y = s * 16 + (i >> 8);
    if (id && y >= STAGE.floor && y <= STAGE.top) yield [`${i & 15} ${y} ${(i >> 4) & 15}`, id];
  }
  function container(r: Reader, most: number): (i: number) => number {
    const bits = r.byte();
    let palette: number[] | null = null;
    if (bits === 0 && pv >= 757) { const only = r.varint(); if (pv < 770) r.varint(); return () => only; }
    if (bits <= most || pv < 393) palette = Array.from({ length: r.varint() }, () => r.varint());
    if (bits > most) palette = null;
    const spans = pv < 735, per = Math.floor(64 / bits), size = most === 8 ? 4096 : 64;
    const longs = pv >= 770 ? Math.ceil(size / per) : r.varint(), from = r.at, mask = (1n << BigInt(bits)) - 1n;
    r.bytes(longs * 8);
    const word = (k: number) => r.data.readBigUInt64BE(from + k * 8);
    return (i) => {
      let raw: bigint;
      if (spans) {
        const bit = i * bits, k = bit >> 6, off = bit & 63;
        raw = word(k) >> BigInt(off);
        if (off + bits > 64) raw |= word(k + 1) << BigInt(64 - off);
      } else raw = word(Math.floor(i / per)) >> BigInt((i % per) * bits);
      const value = Number(raw & mask);
      return palette ? palette[value] : value;
    };
  }
}
