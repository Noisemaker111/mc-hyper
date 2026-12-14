// The lived-in base (docs/real-lag.md "Lived-in base") as data: block positions, the console commands that build it, and
// the geometry the scripted actions and the verification need. Pure: no server, so it is unit-tested and its hash keys
// the template world. Mod and block ids here are scenario data (what players build), never patch logic.
//
// Layout around the base origin (ox, oz), every part above terrain (the volume is cleared first):
//   A  Pipez    x ox+8..ox+103, rows every 3 blocks in z from oz-64: one serpentine item network at y+1, extractors under
//               full barrels (y+2, ultimate upgrade), mostly full destination barrels at y. The pipe action extends and
//               shortens the far end of the network.
//   B  Storage  a Functional Storage controller at (ox-24, y+10, oz) with its drawers in its linking range (x+1..x+8,
//               17 x 17 per column), an AE2 cable bus west of it (storage bus on the controller, import bus on a barrel of
//               an item that fits in no drawer), powered by a creative energy cell. The bot clicks the controller's face.
//   E  Entities a glass-floored, roofed yard at x ox-96..ox-41: pens of animals, villagers with bee hives, persistent
//               hostiles, and a pit of item entities (non-stacking gear that never despawns).

export interface BaseSpec {
  y: number; // floor height of the build
  pipes: number; // A: item pipes in one connected network
  extractors: number; // A: extracting pipes, each under a full barrel, with an ultimate upgrade
  destinations: number; // A: mostly full barrels (3 of 27 slots free) the network feeds
  drawers: number; // B: drawers linked to one Functional Storage controller (max 2,312: its linking range)
  mobs: number; // E: animals, villagers, bees (in hives), persistent hostiles
  items: number; // E: item entities
  actions: { everyS: number; windowS: number }; // one scripted action every everyS (pipe, ae2, click in turn); tick cost window
}

export interface P { x: number; y: number; z: number }
export type ActionKind = "pipe-place" | "pipe-break" | "ae2-insert" | "click";

export interface BasePlan {
  spec: BaseSpec;
  origin: { x: number; z: number };
  ids: string[]; // `block:<id>` / `item:<id>` the build needs from the server's jars
  chunks: { x0: number; z0: number; x1: number; z1: number }; // chunk box to force-load
  steps: { name: string; lines: string[] }[]; // console batches, in this order
  geo: {
    pipes: { pos: P; state: string }[]; // every planned pipe with the connections it must show
    extractors: P[]; sources: P[]; destinations: P[];
    pipeEnd: P; pipeExt: P; pipeExtBlock: string; // the action's pipe: placed at pipeExt, connecting back to pipeEnd
    controller: P; drawers: P[]; fitDrawers: P[]; // fitDrawers hold the item the AE2 action inserts
    ae2Source: P; clickerAt: { x: number; y: number; z: number }; clickFace: number;
    tag: string; // every summoned base entity carries it
  };
}

const PIPE = "pipez:item_pipe";
const DIRS: [string, number, number, number][] = [["down", 0, -1, 0], ["up", 0, 1, 0], ["north", 0, 0, -1], ["south", 0, 0, 1], ["west", -1, 0, 0], ["east", 1, 0, 0]];
export const FITS = "minecraft:cobblestone"; // held by some drawers: the AE2 action's item lands in them
export const FITS_NOWHERE = "minecraft:dirt"; // held by no drawer: the import bus and the clicking bot push it at the controller
const SRC_ITEMS = ["cobblestone", "stone", "andesite", "diorite", "granite", "cobbled_deepslate", "tuff", "gravel", "sand", "netherrack"];
const JUNK = ["rotten_flesh", "bone", "string", "spider_eye", "gunpowder", "arrow", "redstone", "coal", "iron_nugget", "gold_nugget", "flint", "feather", "leather", "wheat_seeds", "kelp", "bamboo", "stick", "clay_ball", "glowstone_dust", "lapis_lazuli", "quartz", "slime_ball", "ender_pearl", "blaze_rod"];
const DRAWER_ITEMS = ["cobblestone", "iron_ingot", "gold_ingot", "copper_ingot", "redstone", "coal", "diamond", "emerald", "lapis_lazuli", "quartz", "oak_log", "spruce_log", "birch_log", "sand", "gravel", "andesite", "diorite", "granite", "deepslate", "glass", "bone_meal", "wheat", "carrot", "potato", "sugar_cane", "string", "leather", "feather", "gunpowder", "slime_ball", "ender_pearl", "blaze_rod"];
const GEAR = ["iron_sword", "diamond_sword", "golden_sword", "stone_sword", "iron_pickaxe", "diamond_pickaxe", "iron_axe", "bow", "crossbow", "iron_helmet", "iron_chestplate", "iron_leggings", "iron_boots", "diamond_helmet", "diamond_boots", "golden_chestplate", "chainmail_chestplate", "leather_boots", "shield", "fishing_rod"];
const key = (p: P) => `${p.x},${p.y},${p.z}`;
const stacks = (items: string[], n: number, count = 64) => `[${Array.from({ length: n }, (_, i) => `{Slot:${i}b,id:"minecraft:${items[i % items.length]}",count:${count}}`).join(",")}]`;
/** BlockPos.asLong, as the signed long NBT holds (an unsigned value past 2^63 would not parse as a long). */
export const blockPosLong = (p: P) => BigInt.asIntN(64, (BigInt(p.x & 0x3ffffff) << 38n) | (BigInt(p.z & 0x3ffffff) << 12n) | BigInt(p.y & 0xfff));

/** `pipes=4000,drawers=1700,everyS=5` over a spec: every size is a knob, so cost can be plotted against size. */
export function withOverrides(spec: BaseSpec, overrides?: string): BaseSpec {
  if (!overrides) return spec;
  const out: BaseSpec = { ...spec, actions: { ...spec.actions } };
  for (const kv of overrides.split(",").filter(Boolean)) {
    const [k, v] = kv.split("=");
    const n = Number(v);
    if (!Number.isFinite(n) || n < 0) throw new Error(`--base ${kv}: want <knob>=<number>`);
    if (k === "everyS" || k === "windowS") out.actions[k] = n;
    else if (k in out && k !== "actions") (out as any)[k] = Math.round(n);
    else throw new Error(`--base ${k}: knobs are ${[...Object.keys(spec).filter((x) => x !== "actions"), "everyS", "windowS"].join(", ")}`);
  }
  return out;
}

/** Evenly spaced picks of k items out of xs (deterministic). */
function spread<T>(xs: T[], k: number): T[] {
  if (k <= 0) return [];
  if (k >= xs.length) return xs.slice();
  return Array.from({ length: k }, (_, i) => xs[Math.floor(((i + 0.5) * xs.length) / k)]);
}

/** Every fill of a box split into pieces under the fill command's 32,768-block limit. */
function fillBox(a: P, b: P, block: string): string[] {
  const out: string[] = [];
  const [x0, x1] = [Math.min(a.x, b.x), Math.max(a.x, b.x)], [y0, y1] = [Math.min(a.y, b.y), Math.max(a.y, b.y)], [z0, z1] = [Math.min(a.z, b.z), Math.max(a.z, b.z)];
  const h = y1 - y0 + 1, step = Math.max(1, Math.floor(Math.sqrt(32768 / h)));
  for (let x = x0; x <= x1; x += step) for (let z = z0; z <= z1; z += step)
    out.push(`fill ${x} ${y0} ${z} ${Math.min(x1, x + step - 1)} ${y1} ${Math.min(z1, z + step - 1)} ${block}`);
  return out;
}

export function planBase(spec: BaseSpec, origin: { x: number; z: number }): BasePlan {
  const { x: ox, z: oz } = origin, Y = spec.y;
  const tag = "mhb_base";
  const ids = new Set<string>();
  const steps: BasePlan["steps"] = [];

  // ---- A: Pipez serpentine ----
  const L = 96, x0 = ox + 8, z0 = oz - 64, py = Y + 1;
  const path: P[] = [];
  const isConnector = new Set<string>();
  const rows: P[][] = [];
  for (let k = 0; path.length < spec.pipes; k++) {
    const z = z0 + 3 * k;
    const xs = Array.from({ length: L }, (_, i) => (k % 2 ? x0 + L - 1 - i : x0 + i));
    const row: P[] = [];
    for (const x of xs) { if (path.length >= spec.pipes) break; const p = { x, y: py, z }; path.push(p); row.push(p); }
    rows.push(row);
    for (const dz of [1, 2]) if (path.length < spec.pipes) { const p = { x: xs[L - 1], y: py, z: z + dz }; path.push(p); isConnector.add(key(p)); }
  }
  const inRows = path.filter((p) => !isConnector.has(key(p)));
  const extractors = spread(inRows, spec.extractors);
  const exSet = new Set(extractors.map(key));
  const destinations = spread(inRows.filter((p) => !exSet.has(key(p))), spec.destinations);
  const destSet = new Set(destinations.map(key));
  const pipeSet = new Set(path.map(key));
  const pipeState = (p: P) => {
    const on = DIRS.filter(([, dx, dy, dz]) => pipeSet.has(key({ x: p.x + dx, y: p.y + dy, z: p.z + dz }))).map(([n]) => n);
    if (exSet.has(key(p))) on.push("up");
    if (destSet.has(key(p))) on.push("down");
    return on;
  };
  const pipeCmd = (p: P) => {
    const on = pipeState(p);
    const props = [...on.map((n) => `${n}=true`), ...(exSet.has(key(p)) ? ["has_data=true"] : [])].join(",");
    const nbt = exSet.has(key(p)) ? `{ExtractingSides:[0b,1b,0b,0b,0b,0b],DisconnectedSides:[0b,0b,0b,0b,0b,0b],Upgrades:[{Slot:1b,id:"pipez:ultimate_upgrade",count:1}]}` : "";
    return `setblock ${p.x} ${p.y} ${p.z} ${PIPE}${props ? `[${props}]` : ""}${nbt}`;
  };
  const sources = extractors.map((p) => ({ ...p, y: p.y + 1 }));
  const dests = destinations.map((p) => ({ ...p, y: p.y - 1 }));
  if (spec.pipes > 0) {
    ids.add(`block:${PIPE}`).add("item:pipez:ultimate_upgrade");
    // Pipez walks the whole connected network on every neighbour update (PipeTileEntity.markPipesDirty, O(N^2)), so the
    // order is the build's cost: barrels before pipes (an extracting side with nothing to extract from is cleared), each
    // row on its own (rows 3 blocks apart never touch), then the row joins, each walking only the network built so far.
    steps.push({ name: "A barrels", lines: [
      ...sources.map((p, i) => `setblock ${p.x} ${p.y} ${p.z} minecraft:barrel[facing=up]{Items:${stacks([SRC_ITEMS[i % SRC_ITEMS.length]], 27)}}`),
      ...dests.map((p, i) => `setblock ${p.x} ${p.y} ${p.z} minecraft:barrel[facing=up]{Items:${stacks(JUNK.slice(i % JUNK.length).concat(JUNK), 24)}}`),
    ] });
    steps.push({ name: "A pipe rows", lines: rows.flatMap((r) => r.map(pipeCmd)) });
    steps.push({ name: "A pipe joins", lines: path.filter((p) => isConnector.has(key(p))).map(pipeCmd) });
  }
  const pipeEnd = path.at(-1) ?? { x: x0, y: py, z: z0 };
  const prev = path.at(-2) ?? { ...pipeEnd, x: pipeEnd.x - 1 };
  const pipeExt = { x: 2 * pipeEnd.x - prev.x, y: py, z: 2 * pipeEnd.z - prev.z };
  const back = DIRS.find(([, dx, dy, dz]) => pipeExt.x + dx === pipeEnd.x && pipeExt.y + dy === pipeEnd.y && pipeExt.z + dz === pipeEnd.z)![0];

  // ---- B: Functional Storage controller + drawers, AE2 storage bus and import bus ----
  const C = { x: ox - 24, y: Y + 10, z: oz };
  const drawers: P[] = [];
  const cols: P[][] = [];
  for (let dx = 1; dx <= 8 && drawers.length < spec.drawers; dx++)
    for (let dy = -8; dy <= 8 && drawers.length < spec.drawers; dy++) {
      const col: P[] = [];
      for (let dz = -8; dz <= 8 && drawers.length < spec.drawers; dz++) { const p = { x: C.x + dx, y: C.y + dy, z: C.z + dz }; drawers.push(p); col.push(p); }
      cols.push(col);
    }
  if (drawers.length < spec.drawers) throw new Error(`drawers ${spec.drawers}: one controller's linking range holds at most ${drawers.length}`);
  const fitDrawers: P[] = [];
  const ae2Source = { x: C.x - 2, y: C.y, z: C.z };
  if (spec.drawers > 0) {
    ids.add("block:functionalstorage:storage_controller").add("block:functionalstorage:oak_1").add("block:ae2:cable_bus").add("block:ae2:creative_energy_cell")
      .add("item:ae2:storage_bus").add("item:ae2:import_bus").add("item:ae2:fluix_glass_cable");
    // one fill per 17-drawer column, the item cycling per column: a wall of full drawers, none empty, 1,000 of 2,048 held
    const drawerLines = cols.map((col, i) => {
      const item = DRAWER_ITEMS[i % DRAWER_ITEMS.length];
      if (`minecraft:${item}` === FITS) fitDrawers.push(...col);
      const a = col[0], b = col.at(-1)!;
      return `fill ${a.x} ${a.y} ${a.z} ${b.x} ${b.y} ${b.z} functionalstorage:oak_1[facing=east]{handler:{BigItems:{0:{Amount:1000,Stack:{id:"minecraft:${item}",count:64}}}}}`;
    });
    const links = drawers.map((p, i) => `${i}:${blockPosLong(p)}L`);
    const linkLines = [`setblock ${C.x} ${C.y} ${C.z} functionalstorage:storage_controller[subfacing=north]{connectedDrawers:{${links.slice(0, 100).join(",")}}}`];
    for (let i = 100; i < links.length; i += 200) linkLines.push(`data modify block ${C.x} ${C.y} ${C.z} connectedDrawers merge value {${links.slice(i, i + 200).join(",")}}`);
    steps.push({ name: "B drawers", lines: drawerLines });
    steps.push({ name: "B controller", lines: linkLines });
    // the barrel: dirt (fits nowhere) in 26 slots, and one stack that fits, which the import bus moves once at build
    // time (the proof that AE2 reaches the drawers); the energy cell a tick before the buses (see "B AE2 buses" below)
    steps.push({ name: "B AE2 power", lines: [
      `setblock ${ae2Source.x} ${ae2Source.y} ${ae2Source.z} minecraft:barrel[facing=up]{Items:${stacks([FITS_NOWHERE.slice(10)], 26).replace(/\]$/, `,{Slot:26b,id:"${FITS}",count:16}]`)}}`,
      `setblock ${C.x - 1} ${C.y + 1} ${C.z} ae2:creative_energy_cell`,
    ] });
  }

  // ---- E: entities ----
  const ex0 = ox - 96, ex1 = ox - 41, ez0 = oz - 28, ez1 = oz + 27, fy = Y;
  if (spec.mobs + spec.items > 0) {
    const half = { x: Math.floor((ex0 + ex1) / 2), z: Math.floor((ez0 + ez1) / 2) };
    steps.push({ name: "E yard", lines: [
      ...fillBox({ x: ex0, y: fy, z: ez0 }, { x: ex1, y: fy, z: ez1 }, "minecraft:glass"), // mobs never spawn on glass
      ...fillBox({ x: ex0, y: fy + 1, z: ez0 }, { x: ex1, y: fy + 3, z: ez1 }, "minecraft:stone_bricks"),
      ...fillBox({ x: ex0 + 1, y: fy + 1, z: ez0 + 1 }, { x: ex1 - 1, y: fy + 3, z: ez1 - 1 }, "minecraft:air"),
      ...fillBox({ x: half.x, y: fy + 1, z: ez0 }, { x: half.x, y: fy + 3, z: ez1 }, "minecraft:stone_bricks"),
      ...fillBox({ x: ex0, y: fy + 1, z: half.z }, { x: ex1, y: fy + 3, z: half.z }, "minecraft:stone_bricks"),
      ...fillBox({ x: ex0, y: fy + 4, z: ez0 }, { x: ex1, y: fy + 4, z: ez1 }, "minecraft:glass"),
    ] });
    const pens = [
      { x0: ex0 + 1, z0: ez0 + 1, x1: half.x - 1, z1: half.z - 1 }, { x0: half.x + 1, z0: ez0 + 1, x1: ex1 - 1, z1: half.z - 1 },
      { x0: ex0 + 1, z0: half.z + 1, x1: half.x - 1, z1: ez1 - 1 }, { x0: half.x + 1, z0: half.z + 1, x1: ex1 - 1, z1: ez1 - 1 },
    ];
    const grid = (pen: typeof pens[0], n: number) => {
      const w = pen.x1 - pen.x0 + 0.6, d = pen.z1 - pen.z0 + 0.6, side = Math.ceil(Math.sqrt((n * w) / d));
      const rowsN = Math.ceil(n / side);
      return Array.from({ length: n }, (_, i) => ({ x: +(pen.x0 + 0.2 + ((i % side) + 0.5) * (w / side)).toFixed(2), z: +(pen.z0 + 0.2 + (Math.floor(i / side) + 0.5) * (d / rowsN)).toFixed(2) }));
    };
    const animals = Math.round(spec.mobs * 0.5), villagers = Math.round(spec.mobs * 0.15), bees = Math.round(spec.mobs * 0.1), hostiles = spec.mobs - animals - villagers - bees;
    const mobLines: string[] = [];
    const A = ["cow", "sheep", "pig", "chicken"], H: [string, string][] = [["husk", ""], ["spider", ""], ["creeper", ""], ["witch", ""], ["slime", ",Size:1"]];
    grid(pens[0], animals).forEach((p, i) => mobLines.push(`summon minecraft:${A[i % A.length]} ${p.x} ${fy + 1} ${p.z} {PersistenceRequired:1b,Tags:["${tag}"]}`));
    grid(pens[1], villagers).forEach((p) => mobLines.push(`summon minecraft:villager ${p.x} ${fy + 1} ${p.z} {PersistenceRequired:1b,Tags:["${tag}"]}`));
    const hives = Math.ceil(bees / 3);
    grid(pens[1], hives).forEach((p, i) => {
      const n = Math.min(3, bees - 3 * i);
      const occ = Array.from({ length: n }, () => `{entity_data:{id:"minecraft:bee",PersistenceRequired:1b,Tags:["${tag}"]},min_ticks_in_hive:600,ticks_in_hive:0}`).join(",");
      mobLines.push(`setblock ${Math.floor(p.x)} ${fy + 3} ${Math.floor(p.z)} minecraft:beehive{bees:[${occ}]}`);
    });
    grid(pens[2], hostiles).forEach((p, i) => { const [h, extra] = H[i % H.length]; mobLines.push(`summon minecraft:${h} ${p.x} ${fy + 1} ${p.z} {PersistenceRequired:1b${extra},Tags:["${tag}"]}`); });
    steps.push({ name: "E mobs", lines: mobLines });
    steps.push({ name: "E items", lines: grid(pens[3], spec.items).map((p, i) => `summon minecraft:item ${p.x} ${fy + 1} ${p.z} {Item:{id:"minecraft:${GEAR[i % GEAR.length]}",count:1},Age:-32768s,PickupDelay:32767s,Tags:["${tag}"]}`) });
  }

  // ---- B's AE2 buses last: the controller has linked its drawers and the energy cell has ticked by then. Placed in the
  // same tick as the cell, right after the controller, the bus never imported (ATM10 8.7 template, 2026-12-14). ----
  if (spec.drawers > 0) steps.push({ name: "B AE2 buses", lines: [
    // enabledKeyTypes as a player-placed bus has them (items and fluids): a bus made from NBT alone came up fluids-only
    // and imported nothing (checked on AE2 19.2 in ATM10 8.7)
    `setblock ${C.x - 1} ${C.y} ${C.z} ae2:cable_bus{cable:{id:"ae2:fluix_glass_cable"},east:{id:"ae2:storage_bus"},west:{id:"ae2:import_bus",enabledKeyTypes:["ae2:i","ae2:f"]}}`,
  ] });

  // ---- clear first, then everything; chunk box to force-load ----
  const bx0 = ex0 - 2, bx1 = Math.max(x0 + L + 2, C.x + 10), bz0 = Math.min(z0, C.z - 9, ez0) - 2, bz1 = Math.max(z0 + 3 * rows.length + 3, C.z + 9, ez1) + 2;
  steps.unshift({ name: "clear", lines: fillBox({ x: bx0, y: Y - 1, z: bz0 }, { x: bx1, y: C.y + 10, z: bz1 }, "minecraft:air") });
  return {
    spec, origin, ids: [...ids].sort(), steps,
    chunks: { x0: bx0 >> 4, z0: bz0 >> 4, x1: bx1 >> 4, z1: bz1 >> 4 },
    geo: {
      pipes: path.map((p) => ({ pos: p, state: pipeState(p).map((n) => `${n}=true`).join(",") })),
      extractors, sources, destinations: dests, pipeEnd, pipeExt, pipeExtBlock: `${PIPE}[${back}=true]`,
      controller: C, drawers, fitDrawers, ae2Source,
      clickerAt: { x: C.x + 0.5, y: C.y - 1, z: C.z - 1.5 }, clickFace: 2, tag,
    },
  };
}
