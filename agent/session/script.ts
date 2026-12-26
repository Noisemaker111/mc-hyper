// What the recorded players do, one step per tick once all have joined. Only `session.ts record` runs this; replays send the recorded bytes.
import { Bot } from "../../tools/bot/bot.ts";
import { Reader, Writer } from "../../tools/bot/proto.ts";

const X = 0, Y = 200, Z = 0;
const position = (x: number, y: number, z: number) => BigInt.asIntN(64, (BigInt(x & 0x3ffffff) << 38n) | (BigInt(z & 0x3ffffff) << 12n) | BigInt(y & 0xfff));
let sequence = 1000;

/** Work the drop-in does in Blood (session.ts `BLOOD`). */
export type Work = "terrain" | "biomes" | "lighting" | "packet-and-chunk-compression" | "packet-and-chunk-decompression" | "who-sees-whom" | "packets-in-batches" | "movement" | "block-collision" | "entity-search" | "path-search" | "surroundings" | "spawning-and-random-ticks";
/** Which of ATM10's mods the server runs (pack.json): 66, or 218 (all that change creature or world code, and what they need). */
export type PackName = "small" | "large";
export interface Session {
  what: string;
  players: number;
  pack?: PackName;
  /** Plain Java runs beside the drop-in: for the speed, and to show the recording still repeats. */
  paired?: true;
  /** server.properties of its own. */
  properties?: Record<string, string | number | boolean>;
  /** What has to run in Blood in it: the work it was made to load, not everything that happens to run. */
  blood: Work[];
  script: (bots: Bot[], step: number) => "stop" | void;
}
const say = (bot: Bot) => (c: string) => bot.send("chat_command", new Writer().str(c));

function journey([bot]: Bot[], step: number): "stop" | void {
  const command = say(bot);
  const dig = (x: number, y: number, z: number) => { bot.send("block_dig", new Writer().varInt(0).i64(position(x, y, z)).u8(1).varInt(sequence++)); bot.send("arm_animation", new Writer().varInt(0)); };
  const hold = (item: string) => command(`item replace entity @s weapon.mainhand with ${item} 64`);
  const fly = (x: number, z: number) => bot.moveTo(x, Y + 3, z, 90);

  if (step === 0) { bot.send("abilities", new Writer().u8(2)); command(`tp @s ${X}.5 ${Y + 3} ${Z}.5`); command("gamerule doDaylightCycle true"); }
  if (step === 2) { bot.send("abilities", new Writer().u8(2)); command(`fill ${X - 12} ${Y} ${Z - 12} ${X + 12} ${Y} ${Z + 12} minecraft:grass_block`); hold("minecraft:stone"); }
  // A wall and lamps placed by hand, then half of it broken again.
  if (step >= 5 && step < 25) bot.useItemOn(X - 4 + ((step - 5) % 5), Y + Math.floor((step - 5) / 5), Z + 2, 1);
  if (step === 25) hold("minecraft:glowstone");
  if (step >= 27 && step < 32) bot.useItemOn(X - 4 + (step - 27), Y, Z - 2, 1);
  if (step >= 32 && step < 44) dig(X - 4 + ((step - 32) % 5), Y + 4 - Math.floor((step - 32) / 5), Z + 2);
  if (step >= 44 && step < 47) dig(X - 4 + (step - 44), Y + 1, Z - 2);
  // Animals, monsters and dropped items for the tracker.
  const mobs = ["cow", "sheep", "pig", "chicken", "zombie", "skeleton", "villager", "rabbit"];
  if (step >= 47 && step < 77) for (let i = 0; i < 4; i++) { const n = (step - 47) * 4 + i; command(`summon minecraft:${mobs[n % mobs.length]} ${X - 9 + (n * 7) % 19} ${Y + 1} ${Z - 9 + (n * 5) % 19}`); }
  // A crowd of 1024 armor stands, doubled ten times: what a mob farm or a decorated base is to the tracker.
  const stand = "{Tags:[\"crowd\"],NoGravity:1b}";
  if (step === 60) command(`summon minecraft:armor_stand ${X - 16} ${Y + 2} ${Z - 16} ${stand}`);
  if (step >= 61 && step < 71) { const n = step - 61, by = 1 << n % 5; command(`execute at @e[tag=crowd] run summon minecraft:armor_stand ${n < 5 ? `~${by} ~ ~` : `~ ~ ~${by}`} ${stand}`); }
  // Out over new land, a rest, and home again: the land behind is saved, dropped and read back.
  const OUT = 80, FAR = 144, REST = 20, BACK = OUT + FAR + REST, END = BACK + FAR;
  if (step >= OUT && step < OUT + FAR) fly(X + 0.5 + (step - OUT + 1), Z + 0.5);
  if (step === OUT + FAR + 5) command("save-all flush");
  if (step >= BACK && step < END) fly(X + 0.5 + FAR - (step - BACK + 1), Z + 0.5);
  // Back and forth between two known places, as with /home or a waystone: each arrival reads the land there from disk.
  const HOPS = 8, EVERY = 12, HELL = END + HOPS * EVERY;
  if (step >= END && step < HELL && (step - END) % EVERY === 6) command(`tp @s ${((step - END) / EVERY | 0) % 2 ? X : X + FAR + 96}.5 ${Y + 3} ${Z}.5`);
  // The Nether: new terrain of the other kind, and light without a sky.
  if (step === HELL + 5) command("execute in minecraft:the_nether run tp @s 0.5 100 0.5");
  if (step === HELL + 40) return "stop";
}

/** A night on open ground: everything the game does by itself in every loaded chunk. */
let field = [0, 0, 0];
function night([bot]: Bot[], step: number): "stop" | void {
  const command = say(bot);
  const at = (x: number, y: number, z: number) => `${field[0] + x} ${field[1] + y} ${field[2] + z}`;
  const fill = (x: number, y: number, z: number, X: number, Y: number, Z: number, block: string) => command(`fill ${at(x, y, z)} ${at(X, Y, Z)} ${block}`);
  if (step === 0) {
    field = [Math.floor(bot.x) + 6, Math.floor(bot.y) + 10, Math.floor(bot.z) + 6];
    for (const c of ["gamerule randomTickSpeed 150", "time set 13500", "effect give @s minecraft:resistance infinite 4 true", "effect give @s minecraft:saturation infinite 4 true", "gamemode survival @s"]) command(c);
  }
  // A field of all that grows, spreads, melts, rusts, burns or falls by random ticks.
  if (step === 3) {
    fill(0, 0, 0, 31, 0, 31, "minecraft:dirt"); fill(0, 1, 0, 31, 8, 31, "minecraft:air"); fill(0, 0, 0, 3, 0, 31, "minecraft:grass_block"); fill(28, 0, 0, 31, 0, 31, "minecraft:mycelium");
    fill(5, 0, 1, 13, 0, 9, "minecraft:farmland[moisture=7]"); fill(9, 0, 1, 9, 0, 9, "minecraft:water");
    fill(5, 1, 1, 8, 1, 3, "minecraft:wheat"); fill(5, 1, 4, 8, 1, 6, "minecraft:carrots"); fill(5, 1, 7, 8, 1, 9, "minecraft:potatoes");
    fill(10, 1, 1, 13, 1, 3, "minecraft:beetroots"); fill(10, 1, 4, 11, 1, 6, "minecraft:melon_stem"); fill(12, 1, 4, 13, 1, 6, "minecraft:pumpkin_stem"); fill(10, 1, 7, 13, 1, 9, "mysticalagriculture:inferium_crop");
  }
  if (step === 4) {
    fill(5, 0, 11, 13, 0, 11, "minecraft:water"); fill(5, 0, 12, 9, 0, 12, "minecraft:sand"); fill(5, 1, 12, 9, 1, 12, "minecraft:sugar_cane"); fill(10, 0, 13, 13, 0, 13, "minecraft:sand");
    for (const x of [10, 12]) command(`setblock ${at(x, 1, 13)} minecraft:cactus`);
    fill(5, 0, 15, 13, 0, 17, "minecraft:podzol"); for (const [i, s] of ["oak", "birch", "spruce", "acacia", "cherry"].entries()) command(`setblock ${at(5 + i * 2, 1, 16)} minecraft:${s}_sapling`);
    fill(15, 3, 1, 21, 7, 7, "minecraft:oak_leaves[distance=7,persistent=false]"); fill(23, 3, 1, 26, 6, 7, "minecraft:birch_leaves[distance=7,persistent=false]");
    fill(15, 0, 10, 20, 0, 15, "minecraft:ice"); command(`setblock ${at(17, 1, 12)} minecraft:glowstone`); fill(22, 1, 10, 26, 1, 15, "minecraft:snow[layers=3]"); command(`setblock ${at(24, 1, 12)} minecraft:lantern`);
    fill(15, 1, 17, 20, 3, 17, "minecraft:copper_block"); fill(22, 1, 17, 26, 3, 17, "minecraft:budding_amethyst"); fill(15, 1, 19, 17, 3, 19, "minecraft:stone"); fill(15, 1, 20, 17, 3, 20, "minecraft:vine[north=true]");
    fill(19, 1, 19, 21, 1, 21, "minecraft:brown_mushroom"); fill(23, 0, 19, 26, 0, 22, "minecraft:warped_nylium"); fill(28, 1, 1, 30, 1, 3, "minecraft:turtle_egg");
  }
  if (step === 5) {
    fill(5, 1, 20, 13, 4, 28, "minecraft:oak_planks"); fill(6, 1, 21, 12, 4, 27, "minecraft:air"); fill(5, 5, 20, 13, 5, 28, "minecraft:white_wool"); fill(7, 0, 22, 8, 0, 23, "minecraft:lava");
    command(`setblock ${at(10, 1, 25)} minecraft:fire`); command(`setblock ${at(9, 6, 24)} minecraft:fire`);
    for (const [i, m] of ["zombie", "spider", "skeleton"].entries()) command(`setblock ${at(18 + i * 4, 1, 27)} minecraft:spawner{SpawnData:{entity:{id:"minecraft:${m}"}},Delay:20,MinSpawnDelay:60,MaxSpawnDelay:120,SpawnCount:3s,SpawnRange:4s,MaxNearbyEntities:8s,RequiredPlayerRange:64s}`);
  }
  if (step === 150) command("weather thunder");
  // Over other land, where the night has begun too.
  if (step === 195) command("gamemode creative @s");
  if (step === 197) { bot.send("abilities", new Writer().u8(2)); command(`tp @s ${at(0, 25, 0)}`); }
  if (step >= 202 && step < 266) bot.moveTo(bot.x + 1.5, field[1] + 25, bot.z, 270);
  if (step === 300) return "stop";
}

/** Creatures where walking is not plain: in water, lava, cobweb and snow, on ice, slime and soul sand, in boats and carts, with the ground changing under them. */
function rough([bot]: Bot[], step: number): "stop" | void {
  const command = say(bot), G = 150, LANE = 7;
  const fill = (x: number, y: number, z: number, X2: number, Y2: number, Z2: number, block: string) => command(`fill ${x} ${y} ${z} ${X2} ${Y2} ${Z2} ${block}`);
  // Seven lanes from x -30 to 30, side by side from z -25, each of its own ground; open to each other, over four chunk borders each way.
  const lanes = ["water", "lava", "blue_ice", "cobweb", "soul_sand", "slime_block", "powder_snow"], z = (lane: number) => -25 + lane * LANE;
  const summon = (what: string, x: number, zz: number, nbt = "", y = G + 1) => command(`summon minecraft:${what} ${x}.5 ${y} ${zz}.5 {PersistenceRequired:1b${nbt}}`);
  if (step === 0) { bot.send("abilities", new Writer().u8(2)); command(`tp @s 0.5 ${G + 6} -30.5`); command("gamerule doMobSpawning false"); command("time set 18000"); command("item replace entity @s weapon.mainhand with minecraft:wheat"); }
  if (step === 12) { bot.send("abilities", new Writer().u8(2)); fill(-32, G - 3, -28, 32, G - 3, 27, "minecraft:stone"); fill(-32, G - 2, -28, 32, G, 27, "minecraft:stone"); fill(-32, G + 1, -28, 32, G + 1, 27, "minecraft:air"); }
  if (step === 13) { for (const w of [-32, 32]) fill(w, G + 1, -28, w, G + 3, 27, "minecraft:glass"); for (const w of [-28, 27]) fill(-32, G + 1, w, 32, G + 3, w, "minecraft:glass"); }
  if (step === 14) for (const [i, b] of lanes.entries()) {
    if (b === "cobweb") for (let x = -28; x <= 28; x += 3) fill(x, G + 1, z(i) + (x & 1), x, G + 2, z(i) + (x & 1) + 2, "minecraft:cobweb");
    else fill(-29, b === "water" || b === "powder_snow" ? G - 1 : G, z(i), 29, G, z(i) + 4, `minecraft:${b}`);
  }
  if (step === 15) { fill(-29, G + 1, z(6) + 5, 29, G + 1, z(6) + 5, "minecraft:rail"); for (let x = -28; x <= 28; x += 8) command(`setblock ${x} ${G + 1} ${z(6) + 5} minecraft:powered_rail[powered=true,shape=east_west]`); for (let x = -20; x <= 20; x += 10) fill(x, G + 1, z(4), x, G + 1, z(4) + 4, "minecraft:oak_fence"); }
  if (step === 16) for (let x = -24; x <= 24; x += 6) { fill(x, G + 1, z(5), x, G + 1, z(5) + 1, "minecraft:honey_block"); fill(x + 2, G + 1, z(5) + 3, x + 2, G + 3, z(5) + 3, "minecraft:scaffolding"); command(`setblock ${x + 3} ${G + 1} ${z(2) + 2} minecraft:oak_door[half=lower,open=false]`); command(`setblock ${x + 3} ${G + 2} ${z(2) + 2} minecraft:oak_door[half=upper,open=false]`); }
  // Prey on one side and hunters on the other, so that they cross; and what swims, floats, hops and flies.
  const herd = ["cow", "sheep", "pig", "villager", "rabbit", "goat"], hunters = ["zombie", "husk", "wolf", "spider", "drowned", "vindicator"], swim = ["cod", "salmon", "squid", "axolotl", "dolphin", "turtle"], odd = ["slime", "frog", "bee", "horse", "cat", "iron_golem", "strider", "magma_cube"];
  if (step >= 18 && step < 26) { const k = step - 18; for (let i = 0; i < 7; i++) { summon(herd[(i + k) % herd.length], -26 + k * 7, z(i) + 2); if (i % 2 === k % 2) summon(hunters[(i + k) % hunters.length], -23 + k * 7, z(6 - i) + 3); } summon(swim[k % swim.length], -24 + k * 6, z(0) + 2, "", G); summon(odd[k], -22 + k * 6, z(k % 7) + 1, odd[k] === "slime" || odd[k] === "magma_cube" ? ",Size:2" : ""); }
  if (step === 26) for (let i = 0; i < 8; i++) {
    command(`summon minecraft:boat ${-24 + i * 6}.5 ${G + 1} ${z(i % 2 ? 0 : 2) + 2}.5 {Type:"oak",Motion:[0.3d,0d,0.${i}d],Passengers:[{id:"minecraft:${["villager", "cow", "zombie", "pig"][i % 4]}",PersistenceRequired:1b}]}`);
    command(`summon minecraft:minecart ${-24 + i * 6}.5 ${G + 1} ${z(6) + 5}.5 {Motion:[0.${i + 2}d,0d,0d]${i % 2 ? `,Passengers:[{id:"minecraft:chicken"}]` : ""}}`);
  }
  // The ground goes and comes under them, walls rise in their way, sand falls on them, pistons push them.
  if (step >= 60 && step < 330 && step % 10 === 0) { const k = (step - 60) / 10, x = -28 + (k * 11) % 50; fill(x, G, z(k % 7), x + 5, G, z(k % 7) + 4, k % 3 ? "minecraft:air" : "minecraft:water"); fill(-28 + (k * 17) % 50, G + 1, z((k * 3) % 7) + 5, -24 + (k * 17) % 50, G + 2, z((k * 3) % 7) + 5, k % 2 ? "minecraft:cobblestone_wall" : "minecraft:air"); }
  if (step >= 65 && step < 330 && step % 10 === 5) { const k = (step - 65) / 10, x = -28 + (k * 11) % 50; fill(x, G, z(k % 7), x + 5, G, z(k % 7) + 4, "minecraft:stone"); fill(-20 + (k * 7) % 40, G + 6, z(k % 7), -18 + (k * 7) % 40, G + 6, z(k % 7) + 3, "minecraft:sand"); }
  if (step === 100) for (let x = -26; x <= 26; x += 4) { command(`setblock ${x} ${G + 1} ${z(1) + 5} minecraft:piston[facing=south]`); }
  if (step >= 110 && step < 330 && step % 12 === 0) fill(-26, G + 2, z(1) + 5, 26, G + 2, z(1) + 5, step % 24 ? "minecraft:redstone_block" : "minecraft:air");
  if (step === 200) command(`summon minecraft:tnt 0.5 ${G + 2} ${z(3) + 2}.5 {fuse:40}`);
  // The player passes low over the lanes with wheat in hand: some follow.
  if (step >= 40 && step < 330) bot.moveTo(24 * Math.sin((step - 40) / 40), G + 2.5, -22 + (step - 40) * 0.15, 0);
  if (step === 350) return "stop";
}

/** Six players among some five hundred creatures in a village square: monsters hunt players and villagers, dogs hunt sheep, villagers work, and the world is saved in the middle of it. */
function crowd(bots: Bot[], step: number): "stop" | void {
  const command = say(bots[0]), G = 120, R = 36;
  const fill = (x: number, y: number, z: number, X2: number, Y2: number, Z2: number, block: string) => command(`fill ${x} ${y} ${z} ${X2} ${Y2} ${Z2} ${block}`);
  if (step === 0) {
    for (const c of ["gamerule doMobSpawning false", "gamerule doDaylightCycle false", "gamerule mobGriefing false", "gamerule maxEntityCramming 0", "time set 13000", "effect give @a minecraft:resistance infinite 4 true", "effect give @a minecraft:fire_resistance infinite 0 true"]) command(c);
    for (const [i, b] of bots.entries()) { b.send("abilities", new Writer().u8(2)); command(`tp ${b.o.name} ${-21 + i * 6}.5 ${G + 6} ${i % 2 ? 12 : -12}.5`); }
  }
  if (step === 14) { for (const b of bots) b.send("abilities", new Writer().u8(2)); fill(-R, G - 1, -R, R, G - 1, R, "minecraft:stone"); fill(-R, G, -R, R, G, R, "minecraft:grass_block"); for (const w of [-R, R]) { fill(w, G + 1, -R, w, G + 3, R, "minecraft:oak_planks"); fill(-R, G + 1, w, R, G + 3, w, "minecraft:oak_planks"); } }
  // Houses with beds and work, a well, hedges and steps: things to walk round, over and to.
  if (step === 15) for (let i = 0; i < 9; i++) {
    const x = -28 + (i % 3) * 24, z = -28 + Math.floor(i / 3) * 24;
    fill(x, G + 1, z, x + 8, G + 4, z + 8, "minecraft:cobblestone hollow"); fill(x + 4, G + 1, z, x + 4, G + 2, z, "minecraft:air"); fill(x + 4, G + 1, z + 8, x + 4, G + 2, z + 8, "minecraft:air"); fill(x + 3, G + 4, z + 3, x + 5, G + 4, z + 5, "minecraft:glowstone");
    for (const [k, w] of ["composter", "smoker", "lectern", "fletching_table"].entries()) command(`setblock ${x + 1 + k * 2} ${G + 1} ${z + 1} minecraft:${w}`);
    for (const k of [1, 3, 5, 7]) { command(`setblock ${x + k} ${G + 1} ${z + 6} minecraft:red_bed[part=foot,facing=south]`); command(`setblock ${x + k} ${G + 1} ${z + 7} minecraft:red_bed[part=head,facing=south]`); }
  }
  if (step === 16) { for (let k = -30; k <= 30; k += 12) { fill(k, G + 1, -18, k + 5, G + 1, -18, "minecraft:oak_leaves"); fill(k, G + 1, 18, k + 5, G + 1, 18, "minecraft:stone_slab"); fill(k, G + 1, 16, k + 5, G + 1, 16, "minecraft:oak_fence"); } fill(-2, G, -2, 2, G, 2, "minecraft:water"); command(`setblock 0 ${G + 1} -4 minecraft:bell`); }
  const kinds = ["cow", "sheep", "villager", "zombie", "pig", "chicken", "villager", "husk", "skeleton", "wolf", "sheep", "spider", "villager", "creeper", "iron_golem", "cat", "horse", "goat", "pillager", "rabbit"];
  if (step >= 18 && step < 42) for (let i = 0; i < 20; i++) {
    const n = (step - 18) * 20 + i, x = -34 + (n * 37) % 69, z = -34 + (n * 23 + Math.floor(n / 69) * 5) % 69;
    command(`summon minecraft:${kinds[n % kinds.length]} ${x}.5 ${G + 1} ${z}.5 {PersistenceRequired:1b}`);
  }
  // Half of them come down to fight on foot, the rest fly low over the square.
  if (step === 52) for (const [i, b] of bots.entries()) if (i % 2) { command(`gamemode survival ${b.o.name}`); command(`tp ${b.o.name} ${-21 + i * 6}.5 ${G + 1} 11.5`); }
  if (step >= 60) for (const [i, b] of bots.entries()) {
    const a = (step - 60) / 30 + i;
    if (i % 2) { if (Math.floor(step / 40) % 2) b.moveTo(b.x + 0.12 * Math.sin(a * 2), b.y, b.z + 0.12 * Math.cos(a * 2), (step * 9) % 360); if (step % 12 === i) b.send("arm_animation", new Writer().varInt(0)); }
    else b.moveTo(b.x + 0.4 * Math.sin(a), b.y, b.z + 0.4 * Math.cos(a), (step * 5) % 360);
  }
  if (step >= 70 && step % 15 === 0) command(`execute as @e[type=minecraft:${["cow", "zombie", "villager", "wolf"][(step / 15) % 4]},limit=12] run damage @s 3 minecraft:player_attack by ${bots[1].o.name}`);
  if (step === 130) command("save-all");
  if (step === 190) return "stop";
}

/** A base at work: powered Mekanism machines, Iron Furnaces, a Create shaft line, Pipez and AE2 moving items between chests, hoppers and redstone. */
function base([bot]: Bot[], step: number): "stop" | void {
  const command = say(bot), G = 140;
  const set = (x: number, y: number, z: number, block: string) => command(`setblock ${x} ${G + y} ${z} ${block}`);
  const fill = (x: number, y: number, z: number, X2: number, Y2: number, Z2: number, block: string) => command(`fill ${x} ${G + y} ${z} ${X2} ${G + Y2} ${Z2} ${block}`);
  const items = (ids: string[], slots: number) => `{Items:[${Array.from({ length: slots }, (_, i) => `{Slot:${i}b,id:"${ids[i % ids.length]}",count:64}`).join(",")}]}`;
  if (step === 0) { bot.send("abilities", new Writer().u8(2)); command(`tp @s 0.5 ${G + 8} -6.5`); command("gamerule doMobSpawning false"); }
  if (step === 12) { bot.send("abilities", new Writer().u8(2)); fill(-32, 0, -20, 32, 0, 40, "minecraft:smooth_stone"); }
  // Machines, each fed from a chest through a hopper above and emptied by one below, along a powered cable.
  const machines: [string, string][] = [["mekanism:crusher", "cobblestone"], ["mekanism:enrichment_chamber", "coal_ore"], ["mekanism:energized_smelter", "raw_iron"], ["mekanism:crusher", "stone"], ["mekanism:energized_smelter", "sand"], ["mekanism:enrichment_chamber", "raw_copper"], ["mekanism:crusher", "cobblestone"], ["mekanism:energized_smelter", "raw_gold"]];
  // Set by command their sides are all shut: power comes in at every side, items at the top, and what is made leaves at the bottom (front, left, right, back, top, bottom).
  const open = "{component_config:{config0:[I;1,1,1,1,1,1],eject0:0b,config3:[I;0,0,0,0,1,4],eject3:1b}}";
  if (step === 14) {
    fill(-24, 3, 0, 24, 3, 0, "mekanism:basic_universal_cable"); for (const x of [-25, 25]) set(x, 3, 0, "enderio:creative_power");
    for (const [i, [m, item]] of machines.entries()) { const x = -22 + i * 6; set(x, 1, 1, "minecraft:chest"); set(x, 2, 1, "minecraft:hopper[facing=down]"); set(x, 3, 1, `${m}[facing=south]${open}`); set(x, 3, 2, "enderio:creative_power"); set(x, 4, 1, "minecraft:hopper[facing=down]"); set(x, 5, 1, `minecraft:barrel[facing=up]${items([`minecraft:${item}`], 27)}`); }
  }
  if (step === 15) for (let i = 0; i < 12; i++) {
    const x = -24 + i * 4, kind = i % 3 ? `ironfurnaces:${i % 2 ? "iron" : "diamond"}_furnace` : "minecraft:furnace";
    set(x, 1, 6, "minecraft:chest"); set(x, 2, 6, "minecraft:hopper[facing=down]"); set(x, 3, 6, kind); set(x, 4, 6, "minecraft:hopper[facing=down]"); set(x, 5, 6, `minecraft:barrel[facing=up]${items(["minecraft:raw_iron", "minecraft:potato"], 27)}`);
    set(x + 1, 3, 6, "minecraft:hopper[facing=west]"); set(x + 1, 4, 6, `minecraft:barrel[facing=up]${items(["minecraft:coal"], 27)}`);
  }
  // Create: one creative motor turns a long shaft line with a gear beside it, millstones fed by hoppers, presses, fans and drills.
  if (step === 16) {
    fill(-20, 2, 12, 20, 2, 12, "create:shaft[axis=x]"); set(-21, 2, 12, "create:creative_motor[facing=east]");
    for (let i = 0; i < 8; i++) { const x = -18 + i * 5; set(x, 2, 12, "create:cogwheel[axis=x]"); set(x, 2, 13, "create:cogwheel[axis=x]"); set(x + 1, 2, 13, ["create:encased_fan[facing=east]", "create:mechanical_drill[facing=east]", "create:encased_chain_drive[axis=x]"][i % 3]); if (i % 3 === 1) set(x + 2, 2, 13, "minecraft:stone"); }
    for (let i = 0; i < 6; i++) { const x = -15 + i * 6; set(x, 1, 16, "create:creative_motor[facing=up]"); set(x, 2, 16, "create:millstone"); set(x, 3, 16, "minecraft:hopper[facing=down]"); set(x, 4, 16, `minecraft:barrel[facing=up]${items(["minecraft:wheat", "minecraft:bone"], 27)}`); }
  }
  // Pipez: chests on the line, every third pipe pulling from the full barrel above it. Barrels go down before pipes.
  if (step === 17) { for (let x = -24; x <= 24; x += 3) { set(x, 4, 22, `minecraft:barrel[facing=up]${items(["minecraft:cobblestone", "minecraft:oak_log", "minecraft:redstone", "minecraft:wheat"], 27)}`); set(x + 1, 2, 22, "minecraft:barrel[facing=up]"); } }
  if (step === 18) for (let x = -24; x <= 25; x++) set(x, 3, 22, `pipez:item_pipe[${[...(x > -24 ? ["west=true"] : []), ...(x < 25 ? ["east=true"] : []), ...[["up=true", "has_data=true"], ["down=true"], []][(x + 24) % 3]].join(",")}]${(x + 24) % 3 ? "" : '{ExtractingSides:[0b,1b,0b,0b,0b,0b],DisconnectedSides:[0b,0b,0b,0b,0b,0b],Upgrades:[{Slot:1b,id:"pipez:ultimate_upgrade",count:1}]}'}`);
  // AE2: import from one barrel, store into a chest, through a powered cable.
  if (step === 19) for (let i = 0; i < 6; i++) {
    const x = -20 + i * 8; set(x - 1, 1, 27, `minecraft:barrel[facing=up]${items(["minecraft:iron_ingot", "minecraft:string", "minecraft:paper"], 27)}`); set(x + 1, 1, 27, i % 2 ? "sophisticatedstorage:chest" : "minecraft:chest"); set(x, 2, 27, "ae2:creative_energy_cell");
    set(x, 1, 27, 'ae2:cable_bus{cable:{id:"ae2:fluix_glass_cable"},east:{id:"ae2:storage_bus"},west:{id:"ae2:import_bus",enabledKeyTypes:["ae2:i","ae2:f"]}}');
  }
  // Vanilla: hopper chains going round, comparators, a clock of observers and pistons, droppers and lamps.
  if (step === 20) for (let i = 0; i < 6; i++) {
    const x = -24 + i * 8; set(x, 1, 32, `minecraft:hopper[facing=east]${items(["minecraft:stick"], 3)}`); set(x + 1, 1, 32, "minecraft:hopper[facing=south]"); set(x + 1, 1, 33, "minecraft:hopper[facing=west]"); set(x, 1, 33, "minecraft:hopper[facing=north]");
    set(x + 2, 1, 32, "minecraft:comparator[facing=west]"); set(x + 3, 1, 32, "minecraft:redstone_wire"); set(x + 4, 1, 32, "minecraft:redstone_lamp"); set(x + 3, 1, 33, `minecraft:dropper[facing=up]${items(["minecraft:gravel"], 9)}`);
    set(x, 1, 36, "minecraft:observer[facing=east]"); set(x + 1, 1, 36, "minecraft:observer[facing=west]"); set(x - 1, 1, 36, "minecraft:sticky_piston[facing=up]"); set(x - 1, 2, 36, "minecraft:slime_block"); set(x + 2, 1, 36, "minecraft:note_block");
  }
  if (step === 21) command(`tp @s 0.5 ${G + 8} 14.5`);
  if (step >= 24 && step < 280) bot.moveTo(20 * Math.sin((step - 24) / 40), G + 8, 14 + 20 * Math.sin((step - 24) / 25), 180);
  // A lever, a chest opened and shut, a pipe taken out and put back: what a player does in one.
  if (step >= 60 && step < 270 && step % 20 === 0) set(-24 + ((step / 20) * 5) % 48, 3, 22, step % 40 ? "minecraft:air" : "pipez:item_pipe[west=true,east=true]");
  // What came of it, asked at the end: the answers are part of the outcome.
  if (step === 282) { for (let i = 0; i < 8; i++) { command(`data get block ${-22 + i * 6} ${G + 1} 1 Items`); command(`data get block ${-22 + i * 6} ${G + 3} 1`); } for (let i = 0; i < 12; i += 3) command(`data get block ${-24 + i * 4} ${G + 1} 6 Items`); }
  if (step === 283) { for (const x of [-18, -8]) command(`data get block ${x} ${G + 2} 13 Speed`); command(`data get block -15 ${G + 2} 16`); for (const x of [-23, 1, 22]) command(`data get block ${x} ${G + 2} 22 Items`); for (const x of [-19, 5]) command(`data get block ${x} ${G + 1} 27`); }
  if (step === 290) return "stop";
}

/** A chest or barrel's contents: `slots` full stacks. */
const full = (id: string, slots = 27) => `{Items:[${Array.from({ length: slots }, (_, i) => `{Slot:${i}b,id:"${id}",count:64}`).join(",")}]}`;

/** One small set-up of a machine base: `w` by `d` blocks, its commands, and the blocks asked at the end what became of them. `p` turns its own coordinates into the world's. */
interface Module { name: string; w: number; d: number; build: (p: (x: number, y: number, z: number) => string) => string[]; ask: [number, number, number][] }
/** An endless power source with a machine on each side, each fed by a hopper from a full chest. */
const fed = (name: string, source: string, machines: string[], input: string): Module => ({ name, w: 5, d: 5, ask: [[3, 0, 2], [1, 0, 2], [2, 0, 3], [2, 0, 1]],
  build: (p) => [`setblock ${p(2, 0, 2)} ${source}`, ...([["east", 1, 0], ["west", -1, 0], ["south", 0, 1], ["north", 0, -1]] as const).flatMap(([f, x, z], i) => [`setblock ${p(2 + x, 0, 2 + z)} ${machines[i % machines.length].replace("FACE", f)}`, `setblock ${p(2 + x, 1, 2 + z)} minecraft:hopper[facing=down]`, `setblock ${p(2 + x, 2, 2 + z)} minecraft:chest${full(input)}`])] });
const MEKANISM = "{component_config:{config0:[I;1,1,1,1,1,1],config3:[I;1,1,1,1,1,1]}}";
/** From the drop-in builder's tools/machine-base.ts, seen working on the real pack. */
const MODULES: Module[] = [
  { name: "furnaces", w: 6, d: 1, ask: [[0, 1, 0], [1, 1, 0], [0, 0, 0]], build: (p) => Array.from({ length: 6 }, (_, i) => [`setblock ${p(i, 0, 0)} minecraft:hopper[facing=down]`, `setblock ${p(i, 1, 0)} minecraft:${["furnace", "blast_furnace", "furnace"][i % 3]}[facing=north]{Items:[{Slot:1b,id:"minecraft:coal_block",count:64}]}`, `setblock ${p(i, 2, 0)} minecraft:hopper[facing=down]`, `setblock ${p(i, 3, 0)} minecraft:barrel${full("minecraft:raw_iron")}`]).flat() },
  { name: "hopper rings", w: 4, d: 2, ask: [[0, 0, 0], [2, 0, 1]], build: (p) => ([["east", 0, 0], ["east", 1, 0], ["east", 2, 0], ["south", 3, 0], ["west", 3, 1], ["west", 2, 1], ["west", 1, 1], ["north", 0, 1]] as const).map(([f, x, z]) => `setblock ${p(x, 0, z)} minecraft:hopper[facing=${f}]{Items:[{Slot:0b,id:"minecraft:cobblestone",count:16},{Slot:1b,id:"minecraft:iron_ingot",count:16}]}`) },
  { name: "observer clocks", w: 4, d: 3, ask: [], build: (p) => [`fill ${p(0, -1, 0)} ${p(3, -1, 2)} minecraft:stone`, `setblock ${p(0, 0, 1)} minecraft:observer[facing=east]`, `setblock ${p(1, 0, 1)} minecraft:observer[facing=west]`, `setblock ${p(2, 0, 1)} minecraft:redstone_wire`, `setblock ${p(3, 0, 1)} minecraft:redstone_lamp`, `setblock ${p(2, 0, 0)} minecraft:piston[facing=up]`] },
  fed("Mekanism", "mekanism:creative_energy_cube[facing=up]{energy_containers:[{Container:0b,stored:9223372036854775807L}],component_config:{config0:[I;4,4,4,4,4,4],eject0:1b}}", [`mekanism:enrichment_chamber[facing=FACE]${MEKANISM}`, `mekanism:enrichment_chamber[facing=FACE]${MEKANISM}`, `mekanism:energized_smelter[facing=FACE]${MEKANISM}`, `mekanism:enrichment_chamber[facing=FACE]${MEKANISM}`], "minecraft:iron_ore"),
  fed("Ender IO", "immersiveengineering:capacitor_creative", ["enderio:alloy_smelter[facing=FACE]{Items:{Size:5,Items:[{Slot:4,id:\"enderio:basic_capacitor\",count:1}]}}", "enderio:sag_mill[facing=FACE]{Items:{Size:7,Items:[{Slot:6,id:\"enderio:basic_capacitor\",count:1}]}}"], "minecraft:raw_iron"),
  fed("AE2", "ae2:creative_energy_cell", ["ae2:controller", "ae2:charger[facing=FACE]", "ae2:inscriber[facing=FACE]", "ae2:molecular_assembler"], "minecraft:iron_ingot"),
  fed("Actually Additions and Oritech", "immersiveengineering:capacitor_creative", ["actuallyadditions:crusher[facing=FACE]", "actuallyadditions:powered_furnace[facing=FACE]", "oritech:powered_furnace_block[facing=FACE]", "oritech:pulverizer_block[facing=FACE]"], "minecraft:raw_iron"),
  fed("Modern Industrialization", "modern_industrialization:creative_storage_unit", ["modern_industrialization:electric_macerator", "modern_industrialization:electric_furnace", "modern_industrialization:electric_compressor"], "minecraft:raw_iron"),
  { name: "Create", w: 12, d: 3, ask: [[0, 0, 1], [9, 0, 1], [4, 2, 1]], build: (p) => [`setblock ${p(0, 0, 1)} create:creative_motor[facing=east]{ScrollValue:128}`, ...Array.from({ length: 8 }, (_, i) => `setblock ${p(1 + i, 0, 1)} create:${i % 2 ? "cogwheel" : "shaft"}[axis=x]`), `setblock ${p(9, 0, 1)} create:encased_fan[facing=east]`,
    `setblock ${p(2, 2, 1)} create:creative_motor[facing=east]{ScrollValue:128}`, `setblock ${p(3, 2, 1)} create:mechanical_press[facing=north]`, `setblock ${p(4, 2, 1)} create:mechanical_press[facing=north]`, `setblock ${p(3, 0, 2)} create:depot`] },
  { name: "Refined Storage", w: 4, d: 1, ask: [[1, 0, 0]], build: (p) => ["creative_controller", "disk_drive", "interface", "grid"].map((b, i) => `setblock ${p(i, 0, 0)} refinedstorage:${b}`) },
  { name: "Integrated Dynamics", w: 3, d: 1, ask: [[2, 0, 0]], build: (p) => ["energy_battery_creative", "cable", "mechanical_squeezer"].map((b, i) => `setblock ${p(i, 0, 0)} integrateddynamics:${b}`) },
  { name: "PneumaticCraft", w: 4, d: 1, ask: [[1, 0, 0], [2, 0, 0]], build: (p) => ["creative_compressor", "pressure_tube", "pneumatic_dynamo", "charging_station"].map((b, i) => `setblock ${p(i, 0, 0)} pneumaticcraft:${b}`) },
  { name: "Sophisticated Storage", w: 4, d: 1, ask: [[2, 0, 0]], build: (p) => [...["controller", "barrel", "iron_barrel"].map((b, i) => `setblock ${p(i, 0, 0)} sophisticatedstorage:${b}`), `setblock ${p(2, 1, 0)} minecraft:hopper[facing=down]{Items:[{Slot:0b,id:"minecraft:cobblestone",count:64}]}`] },
  { name: "farm", w: 6, d: 6, ask: [[0, 0, 0]], build: (p) => [`fill ${p(0, -1, 0)} ${p(5, -1, 5)} minecraft:farmland[moisture=7]`, `fill ${p(0, 0, 0)} ${p(5, 0, 5)} minecraft:wheat`, `setblock ${p(2, -1, 2)} minecraft:water`, `setblock ${p(0, 0, 0)} minecraft:beehive{honey_level:0}`] },
];

/** A late-game base: 12 copies of every module above in 72 loaded chunks, some 650 working machines, hoppers and clocks, with the player flying over it. */
function machines([bot]: Bot[], step: number): "stop" | void {
  const command = say(bot), Y = 200, PER = 90;
  const all: string[] = [], asks: string[] = [];
  for (let col = 0; col < 12; col++) {
    let z = 4;
    for (const m of MODULES) {
      const x = -92 + col * 15, z0 = z, p = (a: number, b: number, c: number) => `${x + a} ${Y + b} ${z0 + c}`;
      all.push(...m.build(p));
      if (col === 0 || col === 6) asks.push(...m.ask.map(([a, b, c]) => `data get block ${p(a, b, c)}`));
      z += m.d + 2;
    }
  }
  const BUILT = 30 + Math.ceil(all.length / PER), WORK = 130, ASK = BUILT + WORK;
  if (step === 0) { bot.send("abilities", new Writer().u8(2)); command(`tp @s 0.5 ${Y + 12} 48.5`); for (const c of ["gamerule doMobSpawning false", "gamerule commandModificationBlockLimit 200000", "forceload add -96 0 96 95"]) command(c); }
  if (step === 12) bot.send("abilities", new Writer().u8(2));
  if (step >= 30 && step < BUILT) for (const c of all.slice((step - 30) * PER, (step - 29) * PER)) command(c);
  if (step >= BUILT && step < ASK) { const a = (step - BUILT) / 35; bot.moveTo(70 * Math.sin(a), Y + 12, 48 + 36 * Math.sin(a * 1.6), 180); }
  // What came of it: the answers are part of the outcome.
  if (step >= ASK && (step - ASK) * 10 < asks.length) for (const c of asks.slice((step - ASK) * 10, (step - ASK) * 10 + 10)) command(c);
  if (step === ASK + Math.ceil(asks.length / 10) + 5) return "stop";
}

/** Where the living things a player was told of are, as their client knows it. */
const SEEN = new WeakMap<Bot, Map<number, [number, number, number]>>(), ALIVE = new WeakMap<Bot, Set<number>>(); // only what lives has attributes: a stroke at an item or an arrow gets a player thrown out
function watch(bot: Bot) {
  const seen = new Map<number, [number, number, number]>(), alive = new Set<number>();
  SEEN.set(bot, seen); ALIVE.set(bot, alive);
  bot.o.onPlay = (name, b) => {
    const r = new Reader(b);
    if (name === "spawn_entity") { const id = r.varInt(); r.bytes(16); r.varInt(); seen.set(id, [r.f64(), r.f64(), r.f64()]); }
    else if (name === "entity_teleport") { const id = r.varInt(); if (seen.has(id)) seen.set(id, [r.f64(), r.f64(), r.f64()]); }
    else if (name === "rel_entity_move" || name === "entity_move_look") { const at = seen.get(r.varInt()); if (at) for (let i = 0; i < 3; i++) at[i] += b.readInt16BE(r.off + i * 2) / 4096; }
    else if (name === "entity_update_attributes") alive.add(r.varInt());
    else if (name === "entity_destroy") for (let n = r.varInt(); n > 0; n--) seen.delete(r.varInt());
  };
}

/** A mob farm two players work: ten dark rooms with a spawner each, water that carries what spawns to a trench, swords along it, and hoppers under it that take the loot to chests. */
function farm(bots: Bot[], step: number): "stop" | void {
  const command = say(bots[0]), G = 150, ROOMS = 10, W = 11, left = -Math.floor((ROOMS * W) / 2);
  const fill = (x: number, y: number, z: number, X2: number, Y2: number, Z2: number, block: string) => command(`fill ${x} ${G + y} ${z} ${X2} ${G + Y2} ${Z2} ${block}`);
  const right = left + ROOMS * W, kinds = ["zombie", "skeleton", "spider", "husk", "creeper", "zombie", "stray", "cave_spider", "witch", "skeleton"];
  if (step === 0) {
    for (const c of ["gamerule doDaylightCycle false", "time set 18000", "gamerule mobGriefing false", "gamerule commandModificationBlockLimit 200000"]) command(c);
    for (const [i, b] of bots.entries()) { watch(b); b.send("abilities", new Writer().u8(2)); command(`tp ${b.o.name} ${i ? right - 6 : left + 6}.5 ${G + 6} 13.5`); }
  }
  if (step === 12) {
    for (const b of bots) b.send("abilities", new Writer().u8(2));
    // Rooms from z 0 to 8 under one roof, the trench at z 9, and the players' walk behind it.
    fill(left - 1, -3, -1, right + 1, -1, 16, "minecraft:stone_bricks"); fill(left - 1, 0, -1, right + 1, 5, 9, "minecraft:stone_bricks");
    for (let i = 0; i < ROOMS; i++) fill(left + i * W + 1, 0, 0, left + i * W + W - 1, 4, 8, "minecraft:air");
    fill(left, -1, 9, right, -1, 9, "minecraft:air"); fill(left, 0, 9, right, 1, 9, "minecraft:air");
  }
  if (step === 13) {
    fill(left, -2, 9, right, -2, 9, "minecraft:hopper[facing=south]"); fill(left, -2, 10, right, -2, 10, "minecraft:chest[facing=south]"); fill(left, -1, 10, right, -1, 10, "minecraft:stone_brick_slab[type=top]");
    for (let i = 0; i < ROOMS; i++) fill(left + i * W + 1, 0, 0, left + i * W + W - 1, 0, 0, "minecraft:water");
  }
  if (step === 14) for (let i = 0; i < ROOMS; i++) command(`setblock ${left + i * W + 6} ${G + 2} 4 minecraft:spawner{SpawnData:{entity:{id:"minecraft:${kinds[i]}"}},Delay:${5 + i}s,MinSpawnDelay:25s,MaxSpawnDelay:50s,SpawnCount:6s,SpawnRange:4s,MaxNearbyEntities:20s,RequiredPlayerRange:128s}`);
  if (step === 15) for (const [i, b] of bots.entries()) {
    command(`gamemode survival ${b.o.name}`); command(`effect give ${b.o.name} minecraft:resistance infinite 4 true`); command(`effect give ${b.o.name} minecraft:saturation infinite 4 true`);
    command(`item replace entity ${b.o.name} weapon.mainhand with minecraft:netherite_sword[enchantments={levels:{"minecraft:sharpness":5,"minecraft:looting":3,"minecraft:sweeping_edge":3}}]`);
    command(`tp ${b.o.name} ${i ? right - 6 : left + 6}.5 ${G} 11.0`);
  }
  // Up and down the trench, each their own half, a stroke at the nearest creature in reach whenever the sword is ready.
  if (step >= 20 && step < 300) for (const [i, b] of bots.entries()) {
    const half = (right - left) / 2 - 8, t = ((step - 20) * 0.2) % (2 * half), along = t < half ? t : 2 * half - t;
    b.moveTo(i ? right - 6.5 - along : left + 6.5 + along, G, 11, 180);
    if ((step + i * 6) % 13) continue;
    const near = [...SEEN.get(b)!].filter(([id]) => ALIVE.get(b)!.has(id)).map(([id, [x, y, z]]) => [id, Math.hypot(x - b.x, y + 0.5 - (b.y + 1.6), z - b.z)] as const).filter(([, d]) => d < 3).sort((p, q) => p[1] - q[1] || p[0] - q[0])[0];
    if (near) b.send("use_entity", new Writer().varInt(near[0]).varInt(1).bool(false));
    b.send("arm_animation", new Writer().varInt(0));
  }
  if (step === 160) command("save-all");
  if (step === 302) { for (let x = left + 2; x < right; x += 5) command(`data get block ${x} ${G - 2} 10 Items`); for (const b of bots) command(`experience query ${b.o.name} points`); command("execute if entity @e[type=!minecraft:item,type=!minecraft:player]"); }
  if (step === 308) return "stop";
}

/** Four players who each explore new land of their own, far apart: four fronts of terrain, structures and light at once, then two of them meet on a third's land. */
function apart(bots: Bot[], step: number): "stop" | void {
  const command = say(bots[0]), Y = 190, FAR = 1500, START = 25, FLY = 64, MEET = START + FLY;
  const from = [[-FAR, -FAR], [FAR, -FAR], [-FAR, FAR], [FAR, FAR]], way = [[1, 0], [0, 1], [-1, 0], [0.7, -0.7]];
  if (step === 0) for (const [i, b] of bots.entries()) { b.send("abilities", new Writer().u8(2)); command(`tp ${b.o.name} ${from[i][0]}.5 ${Y} ${from[i][1]}.5`); }
  if (step === 12) for (const b of bots) b.send("abilities", new Writer().u8(2));
  if (step >= START && step < MEET) for (const [i, b] of bots.entries()) { const n = step - START + 1; b.moveTo(from[i][0] + 0.5 + way[i][0] * n, Y, from[i][1] + 0.5 + way[i][1] * n, [270, 0, 90, 225][i]); }
  if (step === MEET + 4) for (const i of [1, 2]) command(`tp ${bots[i].o.name} ${bots[0].o.name}`);
  if (step === MEET + 14) for (const i of [1, 2]) bots[i].send("abilities", new Writer().u8(2));
  if (step === MEET + 15) command("save-all");
  if (step === MEET + 35) return "stop";
}

/** A session about machines or creatures has no use for the minute that 218 mods' terrain takes; `apart` is the one about land. */
const FLAT = { "level-type": "minecraft:flat", "generate-structures": false };
const EVERYTHING: Work[] = ["terrain", "biomes", "lighting", "packet-and-chunk-compression", "packet-and-chunk-decompression", "who-sees-whom", "packets-in-batches", "movement", "block-collision", "entity-search", "path-search", "surroundings", "spawning-and-random-ticks"];
export const SESSIONS: Record<string, Session> = {
  journey: { what: "one player builds, flies over new land, comes back and enters the Nether", players: 1, paired: true, blood: EVERYTHING, script: journey },
  night: { what: "a night in the open: monsters spawn, crops grow, leaves decay, fire spreads, in 289 chunks", players: 1, properties: { "view-distance": 8, "simulation-distance": 8 }, blood: ["spawning-and-random-ticks", "lighting", "path-search", "surroundings"], script: night },
  crowd: { what: "six players among 480 creatures in a village: hunting, fleeing, working, and a save in the middle", players: 6, blood: ["who-sees-whom", "packets-in-batches", "movement", "block-collision", "entity-search", "path-search"], script: crowd },
  base: { what: "a base at work: powered machines, furnaces, shafts, pipes, item storage, hoppers and redstone", players: 1, blood: ["entity-search", "packets-in-batches", "packet-and-chunk-compression"], script: base },
  rough: { what: "creatures in water, lava, cobweb and boats, on ice and slime, with the ground changing under them", players: 1, blood: ["movement", "block-collision", "path-search", "surroundings"], script: rough },
  machines: { what: "a late-game base on 218 mods: 12 copies of 14 machine set-ups working in 72 loaded chunks", players: 1, pack: "large", properties: FLAT, blood: ["entity-search", "packet-and-chunk-compression"], script: machines },
  farm: { what: "a mob farm on 218 mods: ten spawner rooms, water, two players' swords, hoppers that take the loot", players: 2, pack: "large", properties: FLAT, blood: [], script: farm },
  apart: { what: "four players on 218 mods exploring new land 3,000 blocks from each other", players: 4, pack: "large", properties: { "view-distance": 3, "simulation-distance": 3 }, blood: [], script: apart },
};
