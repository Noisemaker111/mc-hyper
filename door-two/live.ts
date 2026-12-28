// Plays with the mods' own things on a real pack, for what no recording does: our server starts on the pack's folder, a
// player joins and acts, and each outcome is compared with the number the mod's own code gives (named beside it).
//   bun door-two/live.ts <stack>     a stack of truth-pack/server/stacks.json that has checks here: fabric-1.21.1, neoforge-1.21.1
// It is a builder's check, not a score, and no stock server runs. A check that differs, or a line the server says of a mod
// that failed, ends it with 1.
import { spawnSync } from "node:child_process";
import { appendFileSync, existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { Rcon } from "../tools/lib/server.ts";
import { folder, javaFor, stacks } from "../truth-pack/server/folders.ts";
import { load } from "../truth-pack/server/pack.ts";
import { Player } from "../truth-pack/server/player.ts";
import { settings } from "../truth-pack/server/wide.ts";
import { up } from "./session.ts";

const ROOT = join(import.meta.dir, ".."), NAME = "StockBot", PASSWORD = "live";
const stack = process.argv[2] ?? "", def = stacks()[stack];

type Me = Player & { data: (path: string) => Promise<string> };
let failed = 0;
const check = (what: string, got: unknown, want: unknown) => {
  const same = JSON.stringify(got) === JSON.stringify(want);
  if (!same) failed++;
  console.log(`${same ? "ok  " : "FAIL"} ${what}: ${JSON.stringify(got)}${same ? "" : `, the mod says ${JSON.stringify(want)}`}`);
};
const near = (n: number) => Math.round(n * 100) / 100;

// ---- the server --------------------------------------------------------------------------------

function build(): string {
  const out = join(ROOT, ".blood", "live-server"), env = { ...process.env, PATH: `${process.env.HOME}/.blood/bin:${process.env.PATH}` };
  for (const [cwd, ...args] of [[ROOT, "pkg", "fetch"], [join(ROOT, "blood-server/app"), "build", "mchyper_blood.main", "--dev", "--opt", "1", "-o", out]]) {
    const r = spawnSync("blood", args, { cwd, env, encoding: "utf8", maxBuffer: 1 << 28 });
    if (r.status !== 0) throw new Error(`blood ${args[0]}: ${(r.stdout + r.stderr).slice(-3000)}`);
  }
  return out;
}

const free = () => { const s = Bun.listen({ hostname: "127.0.0.1", port: 0, socket: { data() {} } }), p = s.port; s.stop(true); return p; };
function ports(dir: string): [number, number] {
  const [port, rcon] = [free(), free()];
  appendFileSync(join(dir, "server.properties"), `server-port=${port}\nserver-ip=127.0.0.1\nenable-rcon=true\nrcon.port=${rcon}\nrcon.password=${PASSWORD}\n`);
  return [port, rcon];
}
async function start(binary: string, dir: string, own: string, [port, rcon]: [number, number]) {
  const log = join(own, "server.log");
  const child = Bun.spawn([binary, "--pack", dir, "--host", "127.0.0.1", "--write-world", "--aot-cache", join(own, "compiled")],
    { cwd: dir, env: { ...process.env, JAVA_HOME: dirname(dirname(javaFor(def.mc))) }, stdin: "ignore", stdout: Bun.file(log), stderr: Bun.file(log) });
  const said = () => (existsSync(log) ? readFileSync(log, "utf8") : "");
  await Promise.race([up(rcon), child.exited.then((c) => { throw new Error(`the server ended (${c}):\n${said().slice(-3000)}`); })]);
  const console_ = await Rcon.connect(rcon, PASSWORD);
  return { port, said, command: (c: string) => console_.cmd(c), stop: async () => { await console_.cmd("stop").catch(() => {}); await Promise.race([child.exited, Bun.sleep(60_000).then(() => child.kill("SIGKILL"))]); return child.exitCode; } };
}

// ---- the player --------------------------------------------------------------------------------

/** What a real client with these mods answered while it joined, by channel, from the recording of this pack. */
function answers(round: string): Map<string, Buffer> {
  const out = new Map<string, Buffer>();
  for (const line of load<{ sessions: { input: string }[] }>(`wide-${round}`).sessions[0].input.split("\n")) {
    const [, kind, hex] = line.split(" ");
    if (kind !== "C" || !hex?.startsWith("02")) continue;
    const b = Buffer.from(hex, "hex"), n = b[1], channel = b.subarray(2, 2 + n).toString("latin1");
    if (n < 128 && /^[a-z0-9_.-]+:[a-z0-9_./-]+$/.test(channel) && !out.has(channel)) out.set(channel, b.subarray(2 + n));
  }
  return out;
}
/** The channel a client answers on where it is not the one it was asked on. */
const ON: Record<string, string> = {
  "neoforge:network": "minecraft:register", "fabric:registry/sync/direct": "fabric:registry/sync/complete",
  "neoforge:known_registry_data_maps": "neoforge:known_registry_data_maps_reply", "neoforge:extensible_enum_data": "neoforge:extensible_enum_ack", "neoforge:feature_flags": "neoforge:feature_flags_ack",
};
async function join_(server: { port: number; command: (c: string) => Promise<string> }): Promise<Me> {
  const left = answers(stack.split("-")[0]), asked: string[] = [];
  const me = new Player({ host: "127.0.0.1", port: server.port, name: NAME, version: def.mc, neoforge: def.loader === "neoforge", configurationHandler: (channel, body, send) => {
    asked.push(channel);
    // NeoForge asks for a client's channels when it has said its own, not by the list of the server's.
    if (channel === "minecraft:register" && def.loader === "neoforge" || channel === "fabric:registry/sync/direct" && body.length) return;
    const on = ON[channel] ?? channel, said = left.get(on);
    if (!said) return;
    left.delete(on);
    send(on, said);
  } }, server.command) as Me;
  await me.start();
  for (const until = Date.now() + 60_000; !me.spawned; await Bun.sleep(20)) if (me.closed || Date.now() > until) throw new Error(`the player could not join: ${me.closeReason || me.state}, asked ${[...new Set(asked)].join(" ")}`);
  me.data = async (path) => (await server.command(`data get ${path.startsWith("block ") ? path.replace("@", "") : `entity ${path}`}`)).match(/(?:entity|block) data: (.*)$/s)?.[1] ?? "";
  await Bun.sleep(1500);
  return me;
}

// ---- what a player does with a tool ------------------------------------------------------------

const HELD = `${NAME} Inventory[{Slot:0b}]`, GOLEM = "@e[type=minecraft:iron_golem,limit=1]";
/** What the component of the held item has at `path`, as a number; 0 without one. */
const component = async (me: Me, path: string) => parseFloat((await me.data(`${HELD}.components.${path}`)) || "0");
async function hold(me: Me, item: string) {
  const said = await me.command(`item replace entity ${NAME} hotbar.0 with ${item}`);
  if (!/Replaced/.test(said)) throw new Error(`${item}: ${said}`);
  me.hold(0);
  await Bun.sleep(300);
}
/** What a full blow with the held item takes from an iron golem, which wears nothing and is not shoved. */
async function blow(me: Me): Promise<number> {
  await me.command("kill @e[type=minecraft:iron_golem]");
  await Bun.sleep(1200);
  await me.command("summon minecraft:iron_golem 8.5 @100 10.5 {NoAI:1b}");
  await Bun.sleep(1500);
  const before = parseFloat(await me.data(`${GOLEM} Health`));
  me.hit("iron_golem");
  await Bun.sleep(300);
  return near(before - parseFloat(await me.data(`${GOLEM} Health`)));
}
/** Digs a fresh `block` for `ms`; whether it is gone then, and what lies there. */
async function dig(me: Me, block: string, ms: number): Promise<{ gone: boolean; dropped: boolean }> {
  await me.command("kill @e[type=minecraft:item]");
  await me.command("setblock 10 @100 8 minecraft:air");
  await me.command(`setblock 10 @100 8 ${block}`);
  await Bun.sleep(300);
  me.dig(0, 10, 100, 8);
  await Bun.sleep(ms);
  me.dig(2, 10, 100, 8);
  await Bun.sleep(150);
  const gone = /passed/.test(await me.command("execute if block 10 @100 8 minecraft:air"));
  me.dig(1, 10, 100, 8);
  const dropped = /passed/.test(await me.command("execute if entity @e[type=minecraft:item]"));
  await me.command("setblock 10 @100 8 minecraft:air");
  await Bun.sleep(100);
  return { gone, dropped };
}
/** The amounts of attribute changes the client has been told of last, by their ids. */
function told(me: Me): Map<string, number> {
  const out = new Map<string, number>();
  me.heard = (packet, body) => {
    if (packet !== "entity_update_attributes") return;
    const p = me.v.read("play", "toClient", packet, Buffer.from(body));
    for (const a of p.properties) for (const m of a.modifiers) out.set(m.uuid ?? m.id, m.amount);
  };
  return out;
}

// ---- the checks --------------------------------------------------------------------------------

const DAMAGE = `"minecraft:damage"`;
/** Farmer's Delight's `ModItems.knifeItem`: half a point and -2 speed over the tier's; `KnifeItem.postHurtEnemy` costs 1. */
async function knife(me: Me) {
  await hold(me, "farmersdelight:iron_knife");
  check("an iron knife's blow", await blow(me), 3.5);
  check("  costs it", await component(me, DAMAGE), 1);
  // Any block with hardness wears a digger by its tool component, 1.
  check("a knife digs dirt", (await dig(me, "minecraft:dirt", 1000)).gone, true);
  check("  costs it", await component(me, DAMAGE), 2);
  await me.command(`gamemode creative ${NAME}`);
  check("a knife breaks no block in creative (KnifeItem.canAttackBlock)", (await dig(me, "minecraft:stone", 100)).gone, false);
  await me.command(`gamemode survival ${NAME}`);
}

const number = async (me: Me, path: string) => parseFloat((await me.data(`${NAME} ${path}`)) || "NaN");
const ground = async (me: Me) => { for (const c of ["fill 0 @99 0 15 @99 15 minecraft:stone", "fill 0 @100 0 15 @110 15 minecraft:air"]) await me.command(c); };
/** What is left of the food after three seconds of a hunger that takes a point and more every four ticks. */
async function hungry(me: Me): Promise<number> {
  await me.command(`effect give ${NAME} minecraft:hunger 3 200`);
  await Bun.sleep(3300);
  return number(me, "foodLevel");
}
/** Live bombs (`BombEntity` reads `Active`) fall on the player until they are dead; the words of the death, in the order of packets. */
async function bombed(me: Me): Promise<string[]> {
  const words: string[] = [];
  me.heard = (packet, body) => { if (/^(death_combat_event|system_chat)$/.test(packet)) for (const m of body.toString("latin1").matchAll(/death\.attack\.[a-z_.]+/g)) words.push(`${packet} ${m[0]}`); };
  for (let i = 0; i < 12 && (await number(me, "Health")) > 0; i++) {
    await me.command("summon supplementaries:bomb 8.5 @103 8.5 {Active:1b,Motion:[0.0,-0.5,0.0]}");
    await Bun.sleep(900);
  }
  me.heard = undefined;
  return words;
}
/** A mod's own code acting on the player: the effects of Farmer's Delight, and Supplementaries' bombs. */
async function body(me: Me) {
  const speed = `active_effects[{id:"minecraft:speed"}].duration`;
  await me.command(`gamemode creative ${NAME}`);
  await me.command("setblock 10 @100 8 farmersdelight:apple_pie");
  await Bun.sleep(300);
  me.useOn(10, 100, 8);
  await Bun.sleep(3000);
  const left = await number(me, speed);
  me.useOn(10, 100, 8);
  await Bun.sleep(150);
  // PieBlock.consumeBite gives the slice's Speed, 600 ticks, again.
  check("a slice of apple pie three seconds after another gives Speed its whole time again", [left < 560, (await number(me, speed)) > 580], [true, true]);
  await ground(me);
  await me.command(`gamemode survival ${NAME}`);
  await me.command(`effect clear ${NAME}`);
  await me.command(`effect give ${NAME} farmersdelight:nourishment 900`);
  // NourishmentEffect.applyEffectTick takes the exhaustion away every tick.
  check("Nourishment keeps a hungry player fed", await hungry(me), 20);
  await me.command(`effect clear ${NAME}`);
  check("  without it they hunger", (await hungry(me)) < 20, true);
  for (const keep of [true, false]) {
    for (const c of [`gamerule keepInventory ${keep}`, `effect clear ${NAME}`, `clear ${NAME}`, "kill @e[type=!minecraft:player]", `item replace entity ${NAME} hotbar.3 with minecraft:diamond 5`, `experience set ${NAME} 10 levels`]) await me.command(c);
    await Bun.sleep(3300);
    // What the mobs killed above have dropped is not the player's.
    await me.command("kill @e[type=!minecraft:player]");
    // BombEntity.onHitEntity hurts for 1 and explodes, as damage type `bomb_explosion`, whose message is the plain explosion's.
    // ServerPlayer.die tells the player, then everybody.
    check(`bombs kill, keepInventory ${keep}`, await bombed(me), ["death_combat_event death.attack.explosion", "system_chat death.attack.explosion"]);
    const lies = async (kind: string) => /passed/.test(await me.command(`execute if entity @e[type=minecraft:${kind}]`));
    check("  what lies there: things, experience", [await lies("item"), await lies("experience_orb")], [!keep, !keep]);
    await ground(me);
    if ((await number(me, "Health")) <= 0) me.respawn();
    await Bun.sleep(800);
    check("  what they rise with: diamonds, levels, health", [await number(me, "Inventory[{Slot:3b}].count"), await number(me, "XpLevel"), await number(me, "Health")], keep ? [5, 10, 20] : [NaN, 0, 20]);
    await me.command("kill @e[type=!minecraft:player]");
    await me.command(`tp ${NAME} 8.5 @100 8.5`);
    await Bun.sleep(500);
    me.walk(8.5, 100, 8.5);
  }
  await me.command(`clear ${NAME}`);
}
/** Waystones takes a point of experience for every hundred blocks: `[is_not_interdimensional] scaled_add_xp_cost(distance, 0.01)`. */
async function warp(me: Me) {
  const far = 350, ids: string[] = [];
  const click = async (x: number) => { me.useOn(x, 100, 8, 2); await Bun.sleep(400); };
  await me.command(`experience add ${NAME} 100 points`);
  for (const x of [far, 10]) {
    await me.command(`tp ${NAME} ${x - 1.5} @100 8.5`);
    await Bun.sleep(1500);
    await me.command(`fill ${x - 4} @99 4 ${x + 4} @99 12 minecraft:stone`);
    await me.command(`fill ${x - 4} @100 4 ${x + 4} @103 12 minecraft:air`);
    me.walk(x - 1.5, 100, 8.5);
    await hold(me, "waystones:waystone");
    me.useOn(x, 99, 8);
    await Bun.sleep(500);
    if (me.window) me.shut();
    await click(x);
    ids.push(await me.data(`block ${x} @100 8 UUID`));
    if (x === far && me.window) me.shut();
  }
  const words = (ids[0].match(/-?\d+/g) ?? []).map(Number), to = Buffer.alloc(16);
  words.forEach((w, i) => to.writeInt32BE(w, i * 4));
  if (!me.window) await click(10);
  const before = await number(me, "XpTotal");
  me.tell("custom_payload", { channel: "waystones:select_waystone", data: to });
  await Bun.sleep(2000);
  check("a warp of 340 blocks costs", before - (await number(me, "XpTotal")), 3);
  check("  and takes them there", Math.abs((await number(me, "Pos[0]")) - far) < 4, true);
  await me.command(`tp ${NAME} 8.5 @100 8.5`);
  await Bun.sleep(1500);
  await ground(me);
  me.walk(8.5, 100, 8.5);
  await me.command(`clear ${NAME}`);
}
/** Tech Reborn's Quantum chestplate flies only on energy: `QuantumSuitItem.tickArmor`, which RebornCore calls from
 *  its own mixin in `Player.tick`, allows flight above `quantumSuitFlyingCost` and takes it away without. */
async function suit(me: Me) {
  const mayFly = () => number(me, "abilities.mayfly");
  for (const [energy, may] of [[100_000_000, 1], [0, 0], [100_000_000, 1], [0, 0]]) {
    await me.command(`item replace entity ${NAME} armor.chest with techreborn:quantum_chestplate[team_reborn_energy:energy=${energy}L]`);
    await Bun.sleep(600);
    check(`a Quantum chestplate with ${energy ? "energy" : "none"} lets them fly`, await mayFly(), may);
  }
  await me.command(`clear ${NAME}`);
}
/** A death the Blood server brings about is told to the mods: Waystones' `EpitaphDeathHandler` hears it and uses up one
 *  of the epitaphs the dead one carries. */
async function epitaph(me: Me) {
  for (const c of ["gamerule keepInventory true", `clear ${NAME}`]) await me.command(c);
  // An epitaph does not stack, so two lie side by side.
  for (const slot of [3, 4]) {
    const said = await me.command(`item replace entity ${NAME} hotbar.${slot} with waystones:epitaph`);
    if (!/Replaced/.test(said)) throw new Error(`waystones:epitaph: ${said}`);
  }
  const epitaphs = async () => [await number(me, "Inventory[{Slot:3b}].count"), await number(me, "Inventory[{Slot:4b}].count")].filter((n) => n === 1).length;
  await Bun.sleep(600);
  check("the dead one carries epitaphs", await epitaphs(), 2);
  await me.command(`kill ${NAME}`);
  await Bun.sleep(1500);
  check("a death the Blood server brings uses up an epitaph", await epitaphs(), 1);
  let told = false;
  me.heard = (packet, body) => { if (packet === "custom_payload" && body.toString("latin1").includes("mekanism:reset_client")) told = true; };
  me.respawn();
  await Bun.sleep(1500);
  me.heard = undefined;
  // CommonPlayerTracker.respawnEvent sends it on NeoForge's PlayerRespawnEvent.
  if (def.loader === "neoforge") check("  Mekanism is told of the rising", told, true);
  for (const c of ["gamerule keepInventory false", `clear ${NAME}`, `tp ${NAME} 8.5 @100 8.5`]) await me.command(c);
  await Bun.sleep(1500);
  await ground(me);
  me.walk(8.5, 100, 8.5);
}
/** `CommonPlayerTickHandler.onEntityAttacked`: a scuba mask and a tank that holds oxygen cancel magic damage. */
async function scuba(me: Me) {
  const magic = async () => {
    await me.command(`effect give ${NAME} minecraft:instant_health 1 10`);
    await Bun.sleep(600);
    await me.command(`effect give ${NAME} minecraft:instant_damage`);
    await Bun.sleep(600);
    return number(me, "Health");
  };
  await me.command("gamerule naturalRegeneration false");
  check("magic takes six points", await magic(), 14);
  await me.command(`item replace entity ${NAME} armor.head with mekanism:scuba_mask`);
  await me.command(`item replace entity ${NAME} armor.chest with mekanism:scuba_tank[mekanism:chemicals={chemical_tanks:[{id:"mekanism:oxygen",amount:20000L}]},mekanism:scuba_tank_mode=true]`);
  await Bun.sleep(600);
  check("  and nothing through a scuba mask and tank", await magic(), 20);
  for (const c of ["gamerule naturalRegeneration true", `clear ${NAME}`]) await me.command(c);
}
/** A struck mob is there for the weapon's own `hurtEnemy`. */
async function struckMob(me: Me) {
  const golem = async (path: string) => parseFloat(await me.data(`${GOLEM} ${path}`));
  if (def.loader === "fabric") {
    // OmniToolItem.hurtEnemy hurts the target for 8 more, which the blow before it leaves as 8 in all.
    await hold(me, "techreborn:omni_tool[team_reborn_energy:energy=1000000L]");
    check("a charged Omni Tool takes from a golem", await blow(me), 8);
  } else {
    // EntropyManipulatorItem.hurtEnemy spends 1600 AE and sets the target alight for 8 seconds.
    await hold(me, "ae2:entropy_manipulator[ae2:stored_energy=100000.0d]");
    await blow(me);
    const then = await golem("Health");
    await Bun.sleep(2500);
    check("a golem an Entropy Manipulator has struck burns", (await golem("Health")) < then, true);
  }
  await me.command("kill @e[type=minecraft:iron_golem]");
  await me.command(`clear ${NAME}`);
}
/** After a restart: what the mods gave is still there and still works. */
async function again(me: Me) {
  check("Nourishment is there after a restart", await me.data(`${NAME} active_effects[{id:"farmersdelight:nourishment"}].id`), `"farmersdelight:nourishment"`);
  // It leaves a hurt player's food to heal them.
  await me.command(`effect give ${NAME} minecraft:instant_health 1 10`);
  check("  and keeps a hungry player fed", await hungry(me), 20);
  if (def.loader === "fabric") check("RebornCore's flyspeed is kept", near(await number(me, "abilities.flySpeed")), 0.15);
}

const PACKS: Record<string, (me: Me) => Promise<void>> = {
  "fabric-1.21.1": async (me) => {
    await knife(me);
    const energy = `"team_reborn_energy:energy"`, amounts = told(me);
    // DrillItem: 8 when it holds the 50 a block costs, else half; stone needs 6 ticks or 90.
    await hold(me, "techreborn:basic_drill[team_reborn_energy:energy=10000L]");
    check("a charged drill digs stone in half a second", await dig(me, "minecraft:stone", 500), { gone: true, dropped: true });
    check("  for basicDrillCost", await component(me, energy), 9950);
    await hold(me, "techreborn:basic_drill");
    check("an empty one does not", (await dig(me, "minecraft:stone", 500)).gone, false);
    // NanosaberItem: switched on it adds nanosaberDamage 20 and 3 speed, and hurtEnemy costs nanosaberCost.
    await hold(me, "techreborn:nanosaber[team_reborn_energy:energy=1000000L]");
    const off = await blow(me);
    check("a Nano Saber's blow, off, costs", await component(me, energy), 1000000 - 150);
    me.crouch(true);
    await Bun.sleep(150);
    me.useHeld();
    await Bun.sleep(150);
    me.crouch(false);
    await Bun.sleep(300);
    check("it is switched on", await me.data(`${HELD}.components."techreborn:is_active"`), "1b");
    check("on, its blow is stronger by", near((await blow(me)) - off), 20);
    check("  and costs", await component(me, energy), 1000000 - 300);
    check("the client is told its speed", amounts.get("techreborn:nano_saber_attack_speed"), 3);
    await struckMob(me);
    await suit(me);
    await body(me);
    await epitaph(me);
    await warp(me);
    // RebornCoreCommands.flySpeed: a twentieth for each.
    me.type("/reborncore flyspeed 3");
    await Bun.sleep(500);
    check("RebornCore's flyspeed 3", near(await number(me, "abilities.flySpeed")), 0.15);
  },
  "neoforge-1.21.1": async (me) => {
    await knife(me);
    const energy = `"mekanism:energy".energy_containers[0]`;
    // ItemAtomicDisassembler.adjustAttributes: disassemblerMaxDamage 20 when it holds a blow's 2000, disassemblerMinDamage 4 when empty.
    await hold(me, "mekanism:atomic_disassembler[mekanism:energy={energy_containers:[1000000L]}]");
    check("a charged Atomic Disassembler's blow", await blow(me), 21);
    check("  costs disassemblerEnergyUsageWeapon", await component(me, energy), 998000);
    // Its normal mode digs at 20 and pays 10 for each of that.
    check("it digs stone in a third of a second", await dig(me, "minecraft:stone", 350), { gone: true, dropped: true });
    check("  for", await component(me, energy), 997800);
    await hold(me, "mekanism:atomic_disassembler");
    check("an empty one's blow", await blow(me), 5);
    check("  and it digs nothing", (await dig(me, "minecraft:stone", 1000)).gone, false);
    await struckMob(me);
    await body(me);
    await epitaph(me);
    await scuba(me);
    await warp(me);
    await me.command("fill 7 @100 7 9 @102 9 minecraft:water");
    await Bun.sleep(3000);
    check("under water they lose their breath", (await number(me, "Air")) < 270, true);
    // CommonPlayerTickHandler.tickEnd fills it from the tank every tick.
    await me.command(`item replace entity ${NAME} armor.head with mekanism:scuba_mask`);
    await me.command(`item replace entity ${NAME} armor.chest with mekanism:scuba_tank[mekanism:chemicals={chemical_tanks:[{id:"mekanism:oxygen",amount:20000L}]},mekanism:scuba_tank_mode=true]`);
    await Bun.sleep(1000);
    check("a scuba mask and tank give it back", await number(me, "Air"), 300);
    await ground(me);
    await me.command(`clear ${NAME}`);
  },
};

if (!def || !PACKS[stack]) throw new Error(`no checks for ${stack}; there are: ${Object.keys(PACKS).join(" ")}`);
const binary = build(), own = mkdtempSync(join(tmpdir(), "live-")), dir = join(own, "server");
try {
  folder(def, dir, settings(767, "mods"), NAME, `world-${stack}`);
  const at = ports(dir);
  const play = async (what: (me: Me) => Promise<void>) => {
    const server = await start(binary, dir, own, at);
    try {
      const me = await join_(server);
      await what(me);
      me.close("done");
      await Bun.sleep(500);
    } finally {
      check("the server stops cleanly", await server.stop(), 0);
      const wrong = server.said().split("\n").filter((l) => l.startsWith("mchyper-blood:") && /could not|failed|cannot/.test(l));
      check("nothing a mod did failed", wrong, []);
      for (const line of server.said().split("\n").filter((l) => l.includes("on the player's tick"))) console.log(line);
    }
  };
  await play(async (me) => {
    await ground(me);
    for (const c of [`gamemode survival ${NAME}`, `clear ${NAME}`, `tp ${NAME} 8.5 @100 8.5`]) await me.command(c);
    await Bun.sleep(500);
    me.walk(8.5, 100, 8.5);
    await Bun.sleep(300);
    await PACKS[stack](me);
    await me.command(`effect give ${NAME} farmersdelight:nourishment 900`);
    await Bun.sleep(300);
  });
  await play(again);
} finally {
  rmSync(own, { recursive: true, force: true });
}
console.log(failed ? `${failed} differ` : "all as the mods say");
process.exit(failed ? 1 : 0);
