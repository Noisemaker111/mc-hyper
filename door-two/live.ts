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

const freePort = () => { const s = Bun.listen({ hostname: "127.0.0.1", port: 0, socket: { data() {} } }), p = s.port; s.stop(true); return p; };
async function start(binary: string, dir: string, own: string) {
  const port = freePort(), rcon = freePort(), log = join(own, "server.log");
  appendFileSync(join(dir, "server.properties"), `server-port=${port}\nserver-ip=127.0.0.1\nenable-rcon=true\nrcon.port=${rcon}\nrcon.password=${PASSWORD}\n`);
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
  me.data = async (path) => (await server.command(`data get entity ${path}`)).match(/entity data: (.*)$/s)?.[1] ?? "";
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
  },
};

if (!def || !PACKS[stack]) throw new Error(`no checks for ${stack}; there are: ${Object.keys(PACKS).join(" ")}`);
const binary = build(), own = mkdtempSync(join(tmpdir(), "live-")), dir = join(own, "server");
try {
  folder(def, dir, settings(767, "mods"), NAME, `world-${stack}`);
  const server = await start(binary, dir, own);
  try {
    const me = await join_(server);
    for (const c of ["fill 0 @99 0 15 @99 15 minecraft:stone", "fill 0 @100 0 15 @110 15 minecraft:air", `gamemode survival ${NAME}`, `clear ${NAME}`, `tp ${NAME} 8.5 @100 8.5`]) await me.command(c);
    await Bun.sleep(500);
    me.walk(8.5, 100, 8.5);
    await Bun.sleep(300);
    await PACKS[stack](me);
    me.close("done");
  } finally {
    check("the server stops cleanly", await server.stop(), 0);
    const wrong = server.said().split("\n").filter((l) => l.startsWith("mchyper-blood:") && /could not|failed|cannot/.test(l));
    check("nothing a mod did failed", wrong, []);
  }
} finally {
  rmSync(own, { recursive: true, force: true });
}
console.log(failed ? `${failed} differ` : "all as the mods say");
process.exit(failed ? 1 : 0);
