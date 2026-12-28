// Records the wider rounds (wide.ts) on real servers: any release, loader, mods and plugins. Like record.ts it is
// the recorder's alone, and what it writes counts only once `record.ts sign` has signed it.
//   bun truth-pack/server/record-any.ts pin                 stacks.json: the exact files of every server folder
//   bun truth-pack/server/record-any.ts version <v>         a release's packet layouts and names (needs `bun install` in blood-refract/e2e)
//   bun truth-pack/server/record-any.ts <round> [takes]     one round; its world is made first if the pack has none
//   bun truth-pack/server/record-any.ts derive [round]      the facts again from the kept traces, no game
import { spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { basename, join, resolve } from "node:path";
import { createHash } from "node:crypto";
import { gunzipSync, gzipSync } from "node:zlib";
import { discoverServerNeoforgeChannels } from "../../tools/bot/bot.ts";
import { deserializeNfChannels, serializeNfChannels } from "../../tools/bot/neoforge.ts";
import { harvestModsDir } from "../../tools/bot/harvest.ts";
import { resolveMods } from "../../tools/lib/fetch.ts";
import { both, GRACE, reliable, TICKS, type Expected } from "./compare.ts";
import { folder, installed, javaFor, stacks, type File, type Loader, type Stack } from "./folders.ts";
import { CACHE, HERE, PACK, RAW, frames, lines, marks, onClockOf, onTicks, save, type Line, type WideRecorded } from "./pack.ts";
import { Player } from "./player.ts";
import { back, modded, NAME, namesFrom, plugins, pluginsBack, Said, today, vanilla, type Names, type Script } from "./scripts.ts";
import { observeAny, type Learned } from "./seen.ts";
import { HOME, settings, versionRound, WIDE } from "./wide.ts";
import { version, type VersionData } from "./wire.ts";

const PASSWORD = "recorder", traces = join(RAW, "../hyper-server-wide");
const children: { kill: (s?: NodeJS.Signals) => void }[] = [];
process.on("exit", () => children.forEach((c) => c.kill("SIGKILL")));
const say = (m: string) => console.error(m);
const freePort = () => { const s = Bun.listen({ hostname: "127.0.0.1", port: 0, socket: { data() {} } }), { port } = s; s.stop(true); return port; };

// ---- releases ----------------------------------------------------------------------------------

function makeVersion(v: string) {
  const require = createRequire(resolve(HERE, "../../blood-refract/e2e/package.json"));
  require("./correct-protocol.cjs")(v);
  const d = require("minecraft-data")(v), p = d.protocol, states: any = {};
  for (const state of ["handshaking", "login", "configuration", "play"]) if (p[state]) states[state] = Object.fromEntries(["toClient", "toServer"].map((dir) => {
    const types = p[state][dir].types, m = types.packet[1][0].type[1].mappings;
    return [dir, { types, names: Object.fromEntries(Object.entries(m).map(([id, n]) => [Number(id), n])) }];
  }));
  const named = (l: any[] | undefined) => Object.fromEntries((l ?? []).map((x) => [x.id, x.name]));
  const old = d.version.version < 477;
  save(`version-${v}`, { protocol: d.version.version, types: p.types, states,
    blocks: d.blocksArray.map((b: any) => [b.name, b.minStateId ?? b.id << 4, b.maxStateId ?? (b.id << 4) + 15, (b.states ?? []).map((s: any) => [s.name, s.values ?? (s.type === "bool" ? ["true", "false"] : Array.from({ length: s.num_values }, (_, i) => String(i)))])]).sort((a: any, b: any) => a[1] - b[1]),
    items: named(d.itemsArray), entities: named(old ? d.entitiesArray.filter((e: any) => e.type !== "object") : d.entitiesArray), objects: old ? named(d.entitiesArray.filter((e: any) => e.type === "object")) : {},
    sounds: named(d.soundsArray), effects: named(d.effectsArray) } satisfies VersionData);
  say(`${v}: protocol ${d.version.version}`);
}

async function pin() {
  const manifest = (await (await fetch("https://piston-meta.mojang.com/mc/game/version_manifest_v2.json")).json()) as any;
  const mojang = async (v: string): Promise<File> => { const m = (await (await fetch(manifest.versions.find((x: any) => x.id === v).url)).json()) as any; return { url: m.downloads.server.url, hash: m.downloads.server.sha1 }; };
  const maven = async (url: string): Promise<File> => ({ url, hash: (await (await fetch(`${url}.sha1`)).text()).trim() });
  const mods = async (mc: string, loader: Loader, roots: string[]) => (await resolveMods(join(CACHE, `mods-${loader}-${mc}.json`), mc, loader, roots)).files.map((f): File => ({ url: f.url, hash: f.sha1, to: `mods/${f.file}` }));
  const out: Record<string, Stack> = {};
  for (const w of Object.values(WIDE)) if (w.stack.startsWith("vanilla-")) out[w.stack] ??= { mc: w.stack.slice(8), loader: "vanilla", server: await mojang(w.stack.slice(8)), files: [] };
  out["fabric-1.21.1"] = { mc: "1.21.1", loader: "fabric", server: await mojang("1.21.1"), loaderVersion: "0.20.1", installer: await maven("https://maven.fabricmc.net/net/fabricmc/fabric-installer/1.0.3/fabric-installer-1.0.3.jar"),
    files: await mods("1.21.1", "fabric", ["fabric-api", "farmers-delight-refabricated", "waystones", "supplementaries", "friends-and-foes", "techreborn", "clumps", "lithium", "ferrite-core"]) };
  const few = JSON.parse(readFileSync(resolve(HERE, "../../door-two/packs/fabric.json"), "utf8")).files as Record<string, { url: string; sha1: string }>;
  out["fabric-few-1.21.1"] = { ...out["fabric-1.21.1"], files: Object.entries(few).filter(([to]) => to.startsWith("mods/")).map(([to, f]) => ({ url: f.url, hash: f.sha1, to })) };
  out["neoforge-1.21.1"] = { mc: "1.21.1", loader: "neoforge", server: await mojang("1.21.1"), installer: await maven("https://maven.neoforged.net/releases/net/neoforged/neoforge/21.1.268/neoforge-21.1.268-installer.jar"),
    files: await mods("1.21.1", "neoforge", ["farmers-delight", "create", "mekanism", "ae2", "waystones", "sophisticated-backpacks", "iron-furnaces", "supplementaries", "curios"]) };
  out["forge-1.20.1"] = { mc: "1.20.1", loader: "forge", server: await mojang("1.20.1"), installer: await maven("https://maven.minecraftforge.net/net/minecraftforge/forge/1.20.1-47.4.28/forge-1.20.1-47.4.28-installer.jar"),
    files: await mods("1.20.1", "forge", ["farmers-delight", "create", "alexs-mobs", "supplementaries"]) };
  const paper = (await (await fetch("https://fill.papermc.io/v3/projects/paper/versions/1.21.1/builds/133", { headers: { "User-Agent": "mc-hyper/1.0 (https://github.com/Noisemaker111/mc-hyper)" } })).json()) as any, jar = paper.downloads["server:default"];
  const corpus = JSON.parse(readFileSync(resolve(HERE, "../../tools/plugin-corpus.json"), "utf8")) as { slug: string; url: string; sha512: string }[];
  out["paper-1.21.1"] = { mc: "1.21.1", loader: "paper", server: await mojang("1.21.1"), installer: { url: jar.url, hash: jar.checksums.sha256 },
    files: PLUGINS.map((slug) => { const c = corpus.find((x) => x.slug === slug); if (!c) throw new Error(`${slug} is not in tools/plugin-corpus.json`); return { url: c.url, hash: c.sha512, to: `plugins/${slug}.jar` }; }) };
  writeFileSync(join(HERE, "stacks.json"), `${JSON.stringify(out, null, 1)}\n`);
  for (const [k, s] of Object.entries(out)) say(`${k}: ${s.files.map((f) => basename(f.to!)).join(" ")}`);
}
const PLUGINS = ["luckperms", "worldedit", "worldguard", "chunky", "coreprotect", "griefprevention", "multiverse-core", "placeholderapi", "sethome", "just-tpa", "veinminer", "itemedit", "minimotd", "tab-was-taken", "vaultunlocked"];

// ---- servers -----------------------------------------------------------------------------------

async function boot(stack: Stack, dir: string, protocol: number, more: Record<string, string | number | boolean> = {}) {
  const port = freePort(), rcon = freePort(), log = join(dir, `server-${port}.log`);
  const set = { ...settings(protocol, stack.loader === "paper" ? "plugins" : "versions"), ...more, "server-port": port, "server-ip": "127.0.0.1", "enable-rcon": true, "rcon.port": rcon, "rcon.password": PASSWORD, "broadcast-rcon-to-ops": false };
  writeFileSync(join(dir, "server.properties"), Object.entries(set).map(([k, v]) => `${k}=${v}\n`).join(""));
  const args = stack.loader === "neoforge" || stack.loader === "forge"
    ? [`@${[...new Bun.Glob("libraries/net/*/**/unix_args.txt").scanSync({ cwd: dir, followSymlinks: true })][0]}`] : ["-jar", { vanilla: "server.jar", paper: "paper.jar", fabric: "fabric-server-launch.jar" }[stack.loader as "vanilla"]];
  const proc = Bun.spawn([javaFor(stack.mc), "-Xmx4G", "-XX:+UseSerialGC", "-XX:TieredStopAtLevel=1", ...args, "nogui"], { cwd: dir, stdin: "pipe", stdout: Bun.file(log), stderr: Bun.file(`${log}.err`) });
  children.push(proc);
  const until = Date.now() + 240_000, text = () => (existsSync(log) ? readFileSync(log, "utf8") : "");
  while (!/RCON running on/.test(text()) || !/Done \(/.test(text())) {
    if (proc.exitCode !== null || Date.now() > until) throw new Error(`${stack.loader} ${stack.mc} did not start: ${log}\n${text().slice(-1500)}`);
    await Bun.sleep(100);
  }
  // Before 1.13 RCON runs commands beside the server's own thread, which now and then stops 1.12.2, and 1.8's never answers:
  // the console is typed into instead, which says nothing back.
  const console_ = protocol >= 393 ? await openRcon(rcon) : { command: async (c: string) => { proc.stdin.write(`${c}\n`); proc.stdin.flush(); await Bun.sleep(3); return ""; }, close: () => {} };
  return { port, command: console_.command, log, stop: async () => { console_.close(); proc.stdin.write("stop\n"); proc.stdin.flush(); await proc.exited; } };
}

/** RCON, one command at a time. A long reply comes in several packets; a second, empty request marks its end. */
async function openRcon(port: number) {
  let buffered = Buffer.alloc(0), wake = () => {};
  const socket = await Bun.connect({ hostname: "127.0.0.1", port, socket: { data(_, d) { buffered = Buffer.concat([buffered, d]); wake(); }, close() { wake(); } } });
  const send = (id: number, type: number, text: string) => { const t = Buffer.from(text), b = Buffer.alloc(t.length + 14); b.writeInt32LE(t.length + 10, 0); b.writeInt32LE(id, 4); b.writeInt32LE(type, 8); t.copy(b, 12); socket.write(b); };
  const reply = async (to: string) => {
    for (const late = Date.now() + 20_000; buffered.length < 4 || buffered.length < buffered.readInt32LE(0) + 4;) {
      if (Date.now() > late) throw new Error(`no answer to ${to}`);
      await Promise.race([new Promise<void>((r) => { wake = r; }), Bun.sleep(1000)]);
    }
    const size = buffered.readInt32LE(0) + 4, text = buffered.subarray(12, size - 2).toString();
    buffered = Buffer.from(buffered.subarray(size));
    return text;
  };
  send(1, 3, PASSWORD);
  await reply("the password");
  return { command: async (c: string) => { send(2, 2, c); return reply(c); }, close: () => socket.end() };
}

async function join_(stack: Stack, client: string, server: { port: number; command: (c: string) => Promise<string> }, channels?: any) {
  const me = new Player({ host: "127.0.0.1", port: server.port, name: NAME, version: client, forge: stack.loader === "forge", neoforge: channels && deserializeNfChannels(channels),
    ...(stack.loader === "fabric" && { configurationHandler: fabric }) }, server.command);
  await me.start();
  for (const until = Date.now() + 60_000; !me.spawned; await Bun.sleep(20)) if (me.closed || Date.now() > until) throw new Error(`the player could not join: ${me.closeReason}`);
  await Bun.sleep(1500);
  me.note("M", "joined");
  return me;
}
/** What a client with Fabric's API and the round's mods answers while it joins; Tech Reborn turns away who cannot hear of its ores. */
function fabric(channel: string, body: Buffer, send: (id: string, data: Buffer) => void) {
  if (channel === "minecraft:register") send(channel, Buffer.from(["fabric:registry/sync/direct", "techreborn:ore_depth", ...body.toString("latin1").split("\0")].join("\0"), "latin1"));
  else if (channel === "fabric:registry/sync/direct" && !body.length) send("fabric:registry/sync/complete", Buffer.alloc(0));
  else if (channel === "c:version") send(channel, Buffer.of(1, 1));
  else if (channel === "fabric:accepted_attachments_v1") send(channel, Buffer.of(0));
  else if (channel === "fabric:custom_ingredient_sync") send(channel, Buffer.of(1, 0));
  else if (channel === "c:register") send(channel, body);
}

/** A flat world with the rules every round keeps, as this very server makes it, and what the game registers. */
async function makeWorld(name: string, stack: Stack, client: string) {
  const dir = join(CACHE, "takes", `world-${name}`), v = version(client), s = new Said(v.protocol);
  rmSync(dir, { recursive: true, force: true });
  folder(stack, dir, {}, NAME);
  const server = await boot(stack, dir, v.protocol);
  for (const [k, x] of Object.entries({ doMobSpawning: "false", doDaylightCycle: "false", doWeatherCycle: "false", mobGriefing: "false", randomTickSpeed: "0", doPatrolSpawning: "false", doTraderSpawning: "false", doInsomnia: "false", spawnRadius: "0" })) await server.command(s.rule(k, x));
  for (const c of ["time set 1000", "weather clear", "save-all"]) await server.command(c);
  if (stack.loader === "neoforge") {
    const channels = await discoverServerNeoforgeChannels("127.0.0.1", server.port, client, say, harvestModsDir(join(installed(stack), "mods")));
    writeFileSync(join(CACHE, `channels-${name}.json`), JSON.stringify(serializeNfChannels(channels)));
  }
  if (stack.loader !== "vanilla" && stack.loader !== "paper") writeFileSync(join(CACHE, `names-${name}.json`), JSON.stringify(await ask(stack, client, server, name)));
  await Bun.sleep(1500);
  await server.stop();
  // Paper rewrites every plugin at its first start, which takes minutes: once is enough.
  if (stack.loader === "paper" && !existsSync(join(installed(stack), "plugins/.paper-remapped"))) cpSync(join(dir, "plugins/.paper-remapped"), join(installed(stack), "plugins/.paper-remapped"), { recursive: true });
  // Only the land around the stage, and nothing a player or this start left.
  for (const junk of ["session.lock", "level.dat_old", "advancements", "stats", "playerdata", "players", "poi", "entities"]) rmSync(join(dir, "world", junk), { recursive: true, force: true });
  const kept = readdirSync(dir).filter((n) => ["world", "config", "defaultconfigs", "bukkit.yml", "spigot.yml"].includes(n) || (n === "plugins"));
  const r = spawnSync("tar", ["--sort=name", "--mtime=2026-01-01", "--owner=0", "--group=0", "--exclude=*.jar", "--exclude=libs", "--exclude=.paper-remapped", "--exclude=cache", "-cJf", join(PACK, `world-${name}.tar.xz`), "-C", dir, ...kept], { env: { ...process.env, XZ_OPT: "-9" }, encoding: "utf8" });
  if (r.status !== 0) throw new Error(r.stderr);
  rmSync(dir, { recursive: true });
}
const channelsOf = (name: string) => (existsSync(join(CACHE, `channels-${name}.json`)) ? JSON.parse(readFileSync(join(CACHE, `channels-${name}.json`), "utf8")) : undefined);

/** Every name the running game completes a command with, and the commands that are not Minecraft's own. */
async function ask(stack: Stack, client: string, server: Awaited<ReturnType<typeof boot>>, name: string): Promise<Names> {
  const me = await join_(stack, client, server, channelsOf(name)), v = me.v;
  let answer: string[] | null = null, commands: string[] = [];
  me.heard = (packet, body) => { if (packet === "tab_complete") answer = v.read("play", "toClient", packet, Buffer.from(body)).matches.map((m: any) => m.match ?? m); };
  const complete = async (text: string) => { answer = null; me.tell("tab_complete", { transactionId: 7, text }); for (const end = Date.now() + 10_000; !answer; await Bun.sleep(20)) if (Date.now() > end) throw new Error(`no completions of ${text}`); return answer as string[]; };
  // An answer holds a thousand names at most, so each mod is asked for by itself.
  const spaces = ["minecraft", ...new Set(readdirSync(join(installed(stack), "mods")).flatMap((jar) => spawnSync("unzip", ["-Z1", join(installed(stack), "mods", jar), "assets/*/lang/*", "assets/*/blockstates/*", "data/*/recipe*/*"], { encoding: "utf8", maxBuffer: 1 << 28 }).stdout.split("\n").map((f) => f.split("/")[1]).filter((n) => n && n !== "minecraft")))];
  const every = async (text: string) => { const l: string[] = []; for (const n of spaces) l.push(...(await complete(`${text}${n}:`))); return [...new Set(l)]; };
  const out = { blocks: await every("/setblock 0 0 0 "), items: await every("/give @s "), mobs: await every("/summon "), commands };
  const own = new Set("advancement attribute ban ban-ip banlist bossbar clear clone damage data datapack debug defaultgamemode deop difficulty effect enchant execute experience fill fillbiome forceload function gamemode gamerule give help item jfr kick kill list locate loot me msg op pardon pardon-ip particle perf place playsound random recipe reload return ride rotate save-all save-off save-on say schedule scoreboard seed setblock setidletimeout setworldspawn spawnpoint spectate spreadplayers stop stopwatch summon tag team teammsg teleport tell tellraw test tick time title tm tp transfer trigger w weather whitelist worldborder xp".split(" "));
  out.commands = (await complete("/")).filter((c) => !own.has(c) && !c.includes(":"));
  me.close("asked");
  return out;
}

// ---- rounds ------------------------------------------------------------------------------------

const SCRIPTS: Record<string, Script> = { vanilla, modded, plugins };

async function take(round: string, n: number) {
  const w = WIDE[round], stack = stacks()[w.stack], dir = join(CACHE, "takes", `${round}-${n}`), kept = join(traces, round);
  const names: Names = existsSync(join(CACHE, `names-${w.stack}.json`)) ? JSON.parse(readFileSync(join(CACHE, `names-${w.stack}.json`), "utf8")) : namesFrom(version(w.client));
  rmSync(dir, { recursive: true, force: true });
  folder(stack, dir, {}, NAME, `world-${w.stack}`);
  const seen: Buffer[] = [];
  for (let s = 0; s < w.sessions; s++) {
    const server = await boot(stack, dir, version(w.client).protocol), come = () => join_(stack, w.client, server, channelsOf(w.stack));
    // Forge 1.20.1 now and then trips over its own login; the player just comes again.
    const me = await come().catch((e) => { if (stack.loader !== "forge") throw e; say(`again: ${e.message}`); return come(); });
    await (s ? (w.script === "plugins" ? pluginsBack : back) : SCRIPTS[w.script])(me, names);
    seen.push(gzipSync(me.lines.join("\n")));
    // A take is kept whole or not at all.
    if (seen.length === w.sessions) { mkdirSync(kept, { recursive: true }); seen.forEach((t, i) => writeFileSync(join(kept, `${n}-${i}.trace.gz`), t)); }
    me.close("done");
    await Bun.sleep(300);
    await server.stop();
  }
  rmSync(dir, { recursive: true });
}

/** What a command puts, gives or calls up, by today's name. */
const RENAMED: Record<string, string> = { grass: "short_grass" };
const things = (command: string) => { const [, old] = /^summon (\w+) /.exec(command) ?? []; const name = old ?? /^(?:setblock|summon|give|item|replaceitem) .*?minecraft:(\w+)/.exec(command)?.[1] ?? ""; return today(RENAMED[name] ?? name); };

/** Another release's player set to what this release's console said. Asked for are the steps both scripts have in which their
 * commands name the same things, and what clears such a step away. A page of blocks, items or mobs is another where a release has
 * more of them: the console says this release's all the same, for the world has to be as it was when the next step begins. */
function saidAs(own: Line[], home: Line[]): { lines: Line[]; steps: Set<string> } {
  const cut = (all: Line[]) => { const out: { name: string; lines: Line[] }[] = [{ name: "", lines: [] }]; for (const l of all) { out.at(-1)!.lines.push(l); if (l.kind === "K") { out.at(-1)!.name = l.rest; out.push({ name: "", lines: [] }); } } return out; };
  const theirs = new Map(cut(home).map((s) => [s.name, s.lines.filter((l) => l.kind === "R")])), steps = new Set<string>();
  let other = false; // whether what stands is another page's
  const lines_ = cut(own).flatMap((s) => {
    const said = theirs.get(s.name), mine = s.lines.filter((l) => l.kind === "R"), clears = mine.length > 0 && mine.every((l) => l.rest.startsWith("kill @e"));
    other = said?.length !== mine.length || said.some((l, i) => things(l.rest) !== things(mine[i].rest)) || (clears && other);
    if (said?.length !== mine.length) {
      const page = home.findIndex((l) => l.kind === "K" && l.rest === s.name), before = home.findLastIndex((l, i) => i < page && l.kind === "K"), start = s.lines[0].at, end = s.lines.at(-1)!.at;
      const theirs = page < 0 ? [] : home.slice(before + 1, page).filter((l) => l.kind === "R" || l.kind === "A").map((l) => ({ ...l, at: Math.min(end, start + l.at - home[before + 1].at) }));
      return [...s.lines.filter((l) => !/^[RAK]$/.test(l.kind)), ...theirs].sort((a, b) => a.at - b.at).concat(s.lines.filter((l) => l.kind === "K"));
    }
    if (!other) steps.add(s.name);
    let k = 0;
    return s.lines.map((l) => (l.kind === "R" ? { ...l, rest: said[k++].rest } : l));
  });
  return { lines: lines_, steps };
}

/** A trace with each command stock was slow to get to standing where stock answered it: fresh from its start a server takes some
 * hundred milliseconds over the first few, and ours is not early for doing them at once. Less than `TICKS` the scorer allows anyway.
 * A window the client closed in the very millisecond of such a command goes with it: stock ran the two together. */
function settled(all: Line[], close: string): Line[] {
  const out: Line[] = [];
  let held: Line | undefined, shut: Line | undefined;
  const tied = (x: Line, at: number) => x.kind === "C" && x.at === at && x.rest.startsWith(close);
  for (const [i, l] of all.entries()) {
    if (l.kind === "R") {
      const answer = all.slice(i + 1).find((x) => x.kind === "A" || x.kind === "R");
      if (answer?.kind === "A" && answer.at - l.at > TICKS) {
        held = l;
        const at = out.findLastIndex((x) => tied(x, l.at));
        if (at >= 0) shut = out.splice(at, 1)[0];
        continue;
      }
    }
    if (held && tied(l, held.at)) { shut = l; continue; }
    if (l.kind === "A" && held) {
      if (shut) out.push({ ...shut, at: l.at });
      out.push({ ...held, at: l.at });
      held = shut = undefined;
    }
    out.push(l);
  }
  return out;
}

/** A trace with commands given on each other's heels, and the client told nothing between them, in one tick: stock ran them all before it told
 * of any, so a lever something knocks off three milliseconds later was never seen, whichever side of a tick's edge each command was written on. */
function together(all: Line[]): Line[] {
  let last: Line | undefined, given = 0;
  return all.map((l) => {
    if (l.kind === "S") last = undefined;
    if (l.kind !== "R") return l;
    const near = last && l.at - given <= HEELS && Math.floor(l.at / 50) > Math.floor(last.at / 50);
    given = l.at;
    return (last = near ? { ...l, at: last!.at } : l);
  });
}
/** How soon after one command the console gives the next when it waits for nothing but the answer. */
const HEELS = 5;

/** The replayed player's own packets and commands, its console's heights lowered by `lift`. */
function input(all: Line[], v: ReturnType<typeof version>, lift = 0): string {
  let playing = v.protocol < 764;
  const need = new Set(["spawn_entity", "spawn_entity_living", "open_window"].map((n) => v.id("play", "toClient", n)));
  const kept = settled(together(all), v.id("play", "toServer", "close_window").toString(16).padStart(2, "0")).flatMap((l) => {
    if (l.kind === "C") return [`${l.at} C ${l.rest}`];
    if (l.kind === "R") return [`${l.at} R ${l.rest.replace(/@(-?\d+)/g, (_, y) => String(Number(y) - lift))}`];
    if (l.kind !== "S") return [];
    if (!playing) { playing = l.rest === "03"; return []; }
    const id = parseInt(l.rest.slice(0, 2), 16);
    return need.has(id) ? [`${l.at} S ${l.rest.slice(0, 60)}`] : [];
  });
  return [`0 I ${idsOf(v)}`, ...kept, `${all.at(-1)!.at + GRACE} E end`].join("\n");
}
/** The numbers the replayer needs of a release's packets, in the order replay.blood reads them; 255 is one it has not. */
function idsOf(v: ReturnType<typeof version>): string {
  const id = (dir: "toClient" | "toServer", ...names: string[]) => names.map((n) => v.id("play", dir, n)).find((n) => n !== undefined) ?? 255;
  return [id("toServer", "teleport_confirm"), id("toServer", "keep_alive"), id("toServer", "use_entity"), id("toServer", "attack"), id("toServer", "close_window"), id("toServer", "window_click"), id("toServer", "enchant_item"),
    id("toClient", "keep_alive"), id("toClient", "position"), id("toClient", "spawn_entity"), id("toClient", "spawn_entity_living"), id("toClient", "open_window"),
    // Where the position packet tells its number: past the place, look and flags, or first since 1.21.2.
    v.protocol >= 768 ? 0 : 33,
    // Whether a click tells the state it saw, and how long the identity is that stands between an entity's number and kind.
    v.protocol >= 756 ? 1 : 0, v.protocol < 107 ? 0 : 16, id("toClient", "window_items"), id("toClient", "set_slot")].join(" ");
}

/** Whose block and item stood where the script put it by name. */
function learn(all: Line[], v: ReturnType<typeof version>): Learned {
  const out: Learned = { blocks: {}, items: {} }, asked = new Map<string, string>(), slots = new Map<number, string>();
  let playing = false;
  const drop = (n: number) => v.data.blocks.some((b) => n >= b[1] && n <= b[2]);
  for (const l of all) {
    if (l.kind === "R") {
      const b = /^setblock (-?\d+) @?(-?\d+) (-?\d+) ([\w:/.-]+)/.exec(l.rest), i = /^item replace entity \w+ (inventory|hotbar)\.(\d+) with ([\w:/.-]+)/.exec(l.rest);
      if (b) asked.set(`${b[1]} ${b[2]} ${b[3]}`, b[4]);
      if (i) slots.set(i[1] === "hotbar" ? 36 + Number(i[2]) : 9 + Number(i[2]), i[3]);
    }
    if (l.kind !== "S") continue;
    const data = Buffer.from(l.rest, "hex");
    if (l.rest === "03" || v.protocol < 764) playing = true;
    if (!playing) continue;
    const name = v.name("play", "toClient", data[0]);
    if (name === "block_change") try {
      const p = v.read("play", "toClient", name, data.subarray(1)), at = `${p.location.x} ${p.location.y} ${p.location.z}`, want = asked.get(at);
      if (want && !want.startsWith("minecraft:") && !drop(p.type)) { out.blocks[p.type] ??= want; asked.delete(at); }
    } catch {}
    if (name === "set_slot") {
      // The id stands before whatever a mod hung on the item.
      const m = /^(?:.{2})(?:.{2})/.exec(l.rest);
      if (m) try { const p = v.read("play", "toClient", name, data.subarray(1)); const want = slots.get(p.slot); if (want && !want.startsWith("minecraft:") && p.item.itemId > 0 && !v.data.items[p.item.itemId]) out.items[p.item.itemId] ??= want; } catch {}
    }
  }
  return out;
}

/** An old client's takes, the one played first: it plays 1.21.1's commands at its own pace, so the one that seldom left a page standing longer
 * than 1.21.1's own takes did, for nobody saw what 1.21.1 does with it after that. */
function paced(takes: Line[][][], home: Line[][][]): Line[][][] {
  const lengths = (take: Line[][]) => take.map((all) => { let last = 0; return new Map(all.filter((l) => l.kind === "K").map((l) => { const long = l.at - last; last = l.at; return [l.rest, long]; })); });
  const known = home.map(lengths);
  const over = (take: Line[][]) => lengths(take).reduce((sum, steps, s) => sum + [...steps].reduce((n, [name, long]) => {
    const theirs = known.flatMap((h) => h[s]?.get(name) ?? []);
    return n + (theirs.length ? Math.max(0, long - Math.max(...theirs) - TICKS) : 0);
  }, 0), 0);
  const longer = takes.map(over), best = takes[longer.indexOf(Math.min(...longer))];
  return [best, ...takes.filter((t) => t !== best)];
}

/** The takes, the one played first: the one whose steps ran least past the length they usually have. A server that froze for half a second
 * did in one tick what the replayed one does over ten, and what is told tick by tick then cannot be the same. */
function steady(takes: Line[][][]): Line[][][] {
  const lengths = takes.map((take) => take.flatMap((all) => marks([all], 0)[0].map((m) => m.to - m.from)));
  const usual = lengths[0].map((_, i) => lengths.map((l) => l[i]).sort((a, b) => a - b)[lengths.length >> 1]);
  const over = lengths.map((l) => l.reduce((n, long, i) => n + Math.max(0, long - usual[i] - TICKS / 2), 0)), best = takes[over.indexOf(Math.min(...over))];
  return [best, ...takes.filter((t) => t !== best)];
}

/** The mobs whose `aiStep` asks `Mob.isSunBurnTick`, which by day and under open sky throws a die each tick (`nextFloat() * 30 < (light - 0.4) * 2`):
 * about one in three catches fire in the half second it stands, so a few takes may show none. All of these stand under the sky by day. */
const BURNS = /^spawned (zombie|zombie_villager|drowned|skeleton|stray|bogged|phantom)$/;
/** The steps, allowed what the sun may do to who came in them: the flag of being on fire, the hurt, and the health it was called up with. */
const inTheSun = (steps: Expected[]) => steps.map((step) => {
  const burn = step.must.flatMap((m) => BURNS.exec(m[1])?.[1] ?? []), health = (k: string) => step.must.filter((m) => m[1].startsWith(`${k} data `) && m[2] === "20").map((m) => m[1]);
  return burn.length ? { ...step, may: [...new Set([...step.may, "damage event", ...burn.flatMap((k) => [`${k} data 0`, ...health(k)])])].sort() } : step;
});

function derive(round: string) {
  const w = WIDE[round], source = w.of ?? round, v = version(w.client), plain = w.family === "clients";
  const read = (r: string) => { const kept = join(traces, r); return readdirSync(kept).filter((f) => f.endsWith("-0.trace.gz")).map((f) => f.split("-")[0]).sort()
    .map((t) => Array.from({ length: WIDE[r].sessions }, (_, s) => onTicks(lines(gunzipSync(readFileSync(join(kept, `${t}-${s}.trace.gz`))).toString())))); };
  const home = plain ? read(versionRound(HOME)) : [], takes = plain ? paced(read(source), home) : steady(read(source));
  const learned = w.script === "modded" ? learn(takes[0].flat(), v) : undefined;
  const steps = (all: Line[][], of: ReturnType<typeof version>) => { const cut = marks(all, 0), alive = of.id("play", "toServer", "keep_alive").toString(16).padStart(2, "0");
    return reliable(all.map((l) => observeAny(frames(l, 0), of, { plain, learned })), cut, (t, other) => onClockOf({ all: all[t], marks: cut[t] }, { all: all[other], marks: cut[other] }, 0, alive)); };
  const sessions = Array.from({ length: w.sessions }, (_, s) => {
    const all = takes.map((t) => t[s]), own = steps(all, v);
    // Before 1.17 a client's world starts at 0 and Refract shows it 1.21.1's from -64 up.
    if (!plain) return { input: input(all[0], v), steps: inTheSun(own) };
    const as = saidAs(all[0], home[0][s]);
    return { input: input(as.lines, v, v.protocol < 755 ? 64 : 0), steps: both(own, steps(home.map((t) => t[s]), version(HOME)), as.steps).filter((e) => as.steps.has(e.name)) };
  });
  const from = join(traces, source), raw = readdirSync(from).filter((n) => n.endsWith(".gz")).sort().map((n): [string, string] => [n, createHash("sha256").update(readFileSync(join(from, n))).digest("hex")]);
  save(`wide-${round}`, { takes: takes.length, raw, sessions, learned } satisfies WideRecorded);
  const all = sessions.flatMap((s) => s.steps);
  say(`${round}: ${takes.length} takes, ${all.length} steps, ${all.reduce((n, s) => n + s.must.length, 0)} facts`);
}

const [what, count] = process.argv.slice(2);
mkdirSync(PACK, { recursive: true });
if (what === "pin") await pin();
else if (what === "version") for (const v of process.argv.slice(3)) makeVersion(v);
else if (what === "derive") for (const r of count ? [count] : Object.keys(WIDE).filter((r) => existsSync(join(traces, WIDE[r].of ?? r)))) derive(r);
else if (what === "world") await makeWorld(WIDE[count].stack, stacks()[WIDE[count].stack], WIDE[count].client);
else if (what && WIDE[what] && !WIDE[what].of) {
  const w = WIDE[what], stack = stacks()[w.stack];
  installed(stack);
  if (!existsSync(join(PACK, `world-${w.stack}.tar.xz`))) await makeWorld(w.stack, stack, w.client);
  // Takes once made are kept; more are added.
  const missing = Array.from({ length: Number(count ?? 3) }, (_, i) => i).filter((i) => !existsSync(join(traces, what, `${i}-0.trace.gz`)));
  // One at a time: servers side by side slow each other, and a slow take leaves things standing longer than they should.
  for (const i of missing) await take(what, i);
  derive(what);
} else throw new Error(`usage: bun truth-pack/server/record-any.ts pin | version <v> | derive [round] | <round> [takes]; rounds: ${Object.keys(WIDE).filter((r) => !WIDE[r].of).join(" ")}`);
process.exit(0);
