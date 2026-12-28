// The whole of ATM10 on the Blood server: every mod the pack's host installs, in one server, from nothing. Builds the
// server, starts it, says where the time and memory went, and once it has started joins it with a protocol bot.
// Exit 0 only when the bot joined the whole pack, flew through it, and was on disk after the server stopped. x86-64 Linux or Windows.
//   bun tools/atm10.ts [minutes]      how long it may take to answer (default 40)
//   bun tools/atm10.ts --memory       under heaptrack until it holds 9 GiB, then which code holds them
//   bun tools/atm10.ts --mods <a,b>   only the jars whose names start so, with what they require: minutes instead of the whole pack
// This is its builder's check, not a score: nothing here is locked, and no real client or Java runs.
import { spawn, spawnSync } from "node:child_process";
import { appendFileSync, copyFileSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { connect } from "node:net";
import { Bot, discoverServerNeoforgeChannels } from "./bot/bot.ts";
import { Writer } from "./bot/proto.ts";
import { dirname, join } from "node:path";
import { CACHE, freePorts, installed, packs, RCON_PASSWORD, serverFolder } from "../door-two/pack.ts";
import { jdk, ROOT } from "./lib/fetch.ts";
import { resolvePack } from "./lib/pack.ts";
import { withRequired } from "./lib/mods.ts";
import { Rcon } from "./lib/server.ts";

const argv = process.argv.slice(2), only = argv.indexOf("--mods"), FEW = only < 0 ? undefined : argv.splice(only, 2)[1].split(",");
const MEMORY = argv[0] === "--memory", MINUTES = Number((!MEMORY && argv[0]) || 40);
const work = join(ROOT, ".runs", "atm10"), server = join(work, `mchyper-blood${process.platform === "win32" ? ".exe" : ""}`), LOG = join(work, "server.log");
mkdirSync(work, { recursive: true });
writeFileSync(LOG, "");
const began = Date.now(), at = () => `${((Date.now() - began) / 1000).toFixed(0).padStart(5)}s`;
const say = (line: string) => { const l = `${at()} ${line}`; console.log(l); appendFileSync(LOG, `${l}\n`); };

const must = (args: string[], cwd: string) => {
  if (spawnSync(args[0], args.slice(1), { cwd, stdio: "inherit" }).status !== 0) throw new Error(`${args.join(" ")} failed`);
};
must(["blood", "pkg", "fetch"], ROOT);
must(["blood", "build", "mchyper_blood.main", "--dev", "--opt", "1", "--symbols", "-o", server], join(ROOT, "blood-server", "app"));
say("the server is built");

let pack = packs().find((p) => p.name === "atm10")!;
if (FEW) {
  // The player places Mekanism's blocks.
  const mods = withRequired(join((await resolvePack(pack.from!)), "mods"), [...FEW, "Mekanism-"]);
  pack = { ...pack, name: `atm10-${new Bun.CryptoHasher("sha1").update(mods.join()).digest("hex").slice(0, 8)}`, mods };
  say(`only ${mods.length} of its jars: ${mods.join(" ")}`);
}
await installed(pack);
const ports = await freePorts(), dir = await serverFolder(pack, "whole", ports, false);
// The heap the pack's host gives it; a few of its mods need no more than a small machine has.
if (FEW) writeFileSync(join(dir, "user_jvm_args.txt"), "-Xmx4G\n");
else copyFileSync(join(await resolvePack(pack.from!), "user_jvm_args.txt"), join(dir, "user_jvm_args.txt"));
say(`ATM10 is installed: ${readdirSync(join(dir, "mods")).length} mod jars`);

// One jar of ours beside them, so that the server says which channels the player has to declare.
{
  const source = join(ROOT, "tools", "atm10-channels"), classes = join(work, "channels");
  const jar = (name: string) => [...new Bun.Glob(`libraries/net/neoforged/**/${name}`).scanSync({ cwd: dir, absolute: true })][0]!;
  const against = [jar("loader-*.jar"), jar("bus-*.jar"), jar("neoforge-*-universal.jar")].join(process.platform === "win32" ? ";" : ":");
  must([join(dirname(jdk(21)), "javac"), "-d", classes, "-cp", against, join(source, "Channels.java")], work);
  must([join(dirname(jdk(21)), "jar"), "cf", join(dir, "mods", "atm10channels.jar"), "-C", classes, ".", "-C", source, "META-INF"], work);
}

// The server starts itself again for huge pages (`jvm_posix_huge_heap`), and heaptrack does not follow that: with the
// setting already there it goes on as it is.
const env = { ...process.env, JAVA_HOME: dirname(dirname(jdk(21))), ...(MEMORY && { GLIBC_TUNABLES: "glibc.malloc.hugetlb=1" }) };
const command = [server, "--pack", dir, "--host", "127.0.0.1", "--port", String(ports.game), "--write-world", "--aot-cache", join(CACHE, "atm10-compiled")];
if (MEMORY) command.unshift("heaptrack", "-o", join(work, "heap"));
/** One run of the server, from its start to its stop, its log kept in the file and the start of each kind of line shown. */
function launch() {
  const child = spawn(command[0], command.slice(1), { cwd: dir, env });
  const run = { child, ended: undefined as string | undefined };
  child.on("exit", (code, signal) => (run.ended = signal ?? `status ${code}`));
  // A mod may log a line for every block.
  const shown = new Map<string, number>();
  for (const stream of [child.stdout, child.stderr]) {
    let rest = "";
    stream.on("data", (d: Buffer) => {
      const lines = (rest + d).split("\n");
      rest = lines.pop()!;
      for (const line of lines) {
        appendFileSync(LOG, `${at()} ${line}\n`);
        const kind = line.replace(/\d+/g, "#").slice(0, 60), n = (shown.get(kind) ?? 0) + 1;
        shown.set(kind, n);
        if (n <= 5) console.log(`${at()} ${line.slice(0, 400)}`);
      }
    });
  }
  return run;
}
type Run = ReturnType<typeof launch>;

/** The server itself, which under heaptrack is not the process started here. */
const pid = (run: Run) => (MEMORY ? Number(spawnSync("pgrep", ["-f", `^${server} --pack`], { encoding: "utf8" }).stdout.split("\n")[0]) : run.child.pid);
const resident = (run: Run) => Number(/VmRSS:\s+(\d+)/.exec(readFileSync(`/proc/${pid(run)}/status`, "utf8"))?.[1] ?? 0) / 1048576;

/** Resident and swapped GiB and processor seconds of the server, and its resident GiB by kind of mapping. */
const usage = (run: Run) => {
  try {
    if (process.platform === "win32") {
      const r = spawnSync("powershell.exe", ["-NoProfile", "-Command", `$p = Get-Process -Id ${run.child.pid}; "{0:N1} GiB resident, {1:N1} GiB committed, {2:N0} processor s" -f ($p.WorkingSet64/1GB), ($p.PrivateMemorySize64/1GB), $p.CPU`], { encoding: "utf8" });
      return r.stdout.trim() || "gone";
    }
    const id = pid(run), stat = readFileSync(`/proc/${id}/stat`, "utf8"), f = stat.slice(stat.lastIndexOf(")") + 2).split(" ");
    const swapped = Number(/VmSwap:\s+(\d+)/.exec(readFileSync(`/proc/${id}/status`, "utf8"))?.[1] ?? 0) / 1048576;
    const kinds = new Map<string, number>();
    let kind = "";
    for (const line of readFileSync(`/proc/${id}/smaps`, "utf8").split("\n")) {
      const map = /^[0-9a-f]+-[0-9a-f]+ (\S+) \S+ \S+ \S+ *(.*)$/.exec(line);
      if (map) kind = map[1].includes("x") && !map[2] ? "compiled code" : map[2] === "" ? "unnamed memory" : map[2].startsWith("[") ? map[2] : "files";
      else if (line.startsWith("Rss:") || line.startsWith("Swap:")) kinds.set(kind, (kinds.get(kind) ?? 0) + Number(line.split(/\s+/)[1]) / 1048576);
    }
    const by = [...kinds].filter(([, g]) => g >= 0.05).sort((a, b) => b[1] - a[1]).map(([k, g]) => `${k} ${g.toFixed(1)}`).join(", ");
    return `${resident(run).toFixed(1)} GiB (${swapped.toFixed(1)} swapped; ${by}), ${((Number(f[11]) + Number(f[12])) / 100).toFixed(0)} processor s`;
  } catch { return "gone"; }
};
const answers = () => new Promise<boolean>((done) => {
  // The game's port opens before the pack loads; the server opens RCON last.
  const s = connect(ports.rcon, "127.0.0.1", () => (s.destroy(), done(true)));
  s.on("error", () => done(false));
});

/** Waits for the server to answer, saying how it goes; false when it stopped or took too long. */
async function started(run: Run): Promise<boolean> {
  const from = Date.now();
  let up = false;
  for (let next = 30_000; !run.ended && Date.now() - from < MINUTES * 60_000; await Bun.sleep(1000)) {
    if ((up = await answers())) break;
    if (MEMORY) try { if (resident(run) > 9) break; } catch { /* not started yet */ }
    if (Date.now() - from > next) (next += 30_000), say(`still starting: ${usage(run)}`);
  }
  say(up ? `THE SERVER IS UP: ${usage(run)}` : run.ended ? `THE SERVER STOPPED (${run.ended})` : `NO ANSWER after ${MINUTES} min: ${usage(run)}`);
  // Where a server that never answered is: its threads' stacks, three times.
  if (!up && !run.ended && !MEMORY && process.platform === "linux") for (let i = 0; i < 3; i++, await Bun.sleep(10_000)) {
    const r = spawnSync("sudo", ["gdb", "-p", String(pid(run)), "-batch", "-ex", "thread apply all bt 25"], { encoding: "utf8", maxBuffer: 1 << 26 });
    say(`stacks ${i + 1}:\n${(r.stdout ?? String(r.error)).slice(0, 30_000)}`);
  }
  return up;
}
async function stop(run: Run) {
  if (MEMORY && !run.ended) process.kill(pid(run)!, "SIGTERM");
  else run.child.kill("SIGTERM");
  for (let i = 0; i < 900 && !run.ended; i++) await Bun.sleep(1000);
  if (!run.ended) run.child.kill("SIGKILL");
  say(`stopped: ${run.ended ?? "by force"}`);
}

// ---- the player ----

const NAME = "mhjoin0";
let failed = 0;
const check = (what: string, held: boolean, got = "") => {
  if (!held) failed++;
  say(`${held ? "ok  " : "FAIL"} ${what}${held || !got ? "" : `: ${got.slice(0, 600)}`}`);
};
let channels: Awaited<ReturnType<typeof discoverServerNeoforgeChannels>> | undefined;
async function join_(): Promise<Bot> {
  const said = /MHCHANNELS (.+)/.exec(readFileSync(LOG, "utf8"))?.[1];
  if (!said) throw new Error("the server did not say which channels its mods have");
  channels ??= await discoverServerNeoforgeChannels("127.0.0.1", ports.game, "1.21.1", undefined, said.trim().split(" "));
  const bot = new Bot({ host: "127.0.0.1", port: ports.game, name: NAME, version: "1.21.1", neoforge: channels, viewDistance: 10, chunksPerTick: 25 });
  await bot.start();
  // The whole pack on a machine that swaps takes minutes to let a player in.
  for (const until = Date.now() + 900_000; !bot.spawned; await Bun.sleep(100)) if (bot.closed || Date.now() > until) throw new Error(`the player could not join: ${bot.closeReason || bot.state}`);
  await Bun.sleep(3000);
  if (bot.closed) throw new Error(`the player was put out: ${bot.closeReason}`);
  return bot;
}
/** A block's place as `use_item_on` and `block_dig` pack it. */
const packed = (x: number, y: number, z: number) => BigInt.asIntN(64, (BigInt(x & 0x3ffffff) << 38n) | (BigInt(z & 0x3ffffff) << 12n) | BigInt(y & 0xfff));
const PLACED = "mekanism:block_osmium", BROKEN = "mekanism:block_tin", KEEPER = "mekanism:basic_bin";

/** Moves, places two of Mekanism's blocks by hand and breaks one; what a restart has to keep. */
async function play(rcon: Rcon) {
  const bot = await join_();
  check("the player joined", true);
  await rcon.cmd(`gamemode creative ${NAME}`);
  // A flat place first: the ground a world starts on may be in the way of a walk.
  const from = { x: bot.x, z: bot.z }, fx = Math.floor(bot.x), y = Math.floor(bot.y), z = Math.floor(bot.z);
  await rcon.cmd(`fill ${fx - 3} ${y - 1} ${z - 3} ${fx + 6} ${y - 1} ${z + 3} minecraft:stone`);
  await rcon.cmd(`fill ${fx - 3} ${y} ${z - 3} ${fx + 6} ${y + 2} ${z + 3} minecraft:air`);
  await Bun.sleep(500);
  for (let i = 1; i <= 12; i++) { bot.moveTo(from.x + i * 0.25, bot.y, from.z, 0); await Bun.sleep(100); }
  await Bun.sleep(1000);
  const x = Math.floor(bot.x);
  const is = async (at: string, block: string) => { const said = await rcon.cmd(`execute if block ${at} ${block}`); return { held: /passed/.test(said), said }; };
  const moved = await rcon.cmd(`data get entity ${NAME} Pos`);
  check("the player moved", Math.abs(Number(/\[(-?[\d.]+)d/.exec(moved)?.[1]) - (from.x + 3)) < 0.5, moved);
  const spots = { kept: `${x + 2} ${y} ${z}`, broken: `${x} ${y} ${z + 2}`, keeper: `${x - 2} ${y} ${z}` };
  for (const [block, bx, bz] of [[PLACED, x + 2, z], [BROKEN, x, z + 2], [KEEPER, x - 2, z]] as const) {
    const given = await rcon.cmd(`item replace entity ${NAME} hotbar.0 with ${block}`);
    await Bun.sleep(500);
    bot.useItemOn(bx, y - 1, bz, 1);
    await Bun.sleep(1000);
    const there = await is(`${bx} ${y} ${bz}`, block);
    check(`the player placed ${block}`, there.held, `${given} / ${there.said}`);
  }
  // A bin takes what a player uses on its front, which faces north when placed by one looking south; how many it then holds is in the data its mod keeps.
  await rcon.cmd(`item replace entity ${NAME} hotbar.0 with mekanism:ingot_osmium 5`);
  await Bun.sleep(500);
  bot.useItemOn(x - 2, y, z, 2);
  await Bun.sleep(1000);
  const filled = await rcon.cmd(`data get block ${spots.keeper}`);
  check(`the player put items into ${KEEPER}`, filled.includes("mekanism:ingot_osmium"), filled);
  bot.send("block_dig", new Writer().varInt(0).i64(packed(x, y, z + 2)).push(Buffer.from([1])).varInt(100));
  await Bun.sleep(1000);
  const gone = await is(spots.broken, "minecraft:air");
  check(`the player broke ${BROKEN}`, gone.held, gone.said);
  const kept = await rcon.cmd(`data get block ${spots.keeper}`);
  bot.close("done");
  await Bun.sleep(2000);
  return { spots, kept, at: { x: bot.x, z: bot.z } };
}

/** After the restart: the blocks, what the mod's block holds, and the player where they were. */
async function again(rcon: Rcon, was: Awaited<ReturnType<typeof play>>) {
  const bot = await join_();
  check("the player joined again", true);
  check("the player is where they were", Math.abs(bot.x - was.at.x) < 0.5 && Math.abs(bot.z - was.at.z) < 0.5, `${bot.x} ${bot.z}, was ${was.at.x} ${was.at.z}`);
  for (const [what, at, block] of [["the placed block", was.spots.kept, PLACED], ["the broken block's place", was.spots.broken, "minecraft:air"], ["the mod's block with data", was.spots.keeper, KEEPER]]) {
    const said = await rcon.cmd(`execute if block ${at} ${block}`);
    check(`${what} is ${block}`, /passed/.test(said), said);
  }
  const kept = await rcon.cmd(`data get block ${was.spots.keeper}`);
  check("  and holds what it held", kept === was.kept && /data:/.test(kept), `${kept} / before: ${was.kept}`);
  bot.close("done");
}

// ---- the run ----

let run = launch(), up = await started(run);
if (MEMORY) {
  await stop(run);
  const file = readdirSync(work).find((f) => f.startsWith("heap."))!;
  const r = spawnSync("heaptrack_print", ["-f", join(work, file), "-a", "0", "-T", "0", "-l", "0", "-p", "1", "-n", "40", "-s", "4"], { encoding: "utf8", maxBuffer: 1 << 28 });
  say(`who holds the memory at its peak:\n${r.stdout}${r.stderr}`);
  process.exit(0);
}
let was: Awaited<ReturnType<typeof play>> | undefined;
try {
  if (up) was = await play(await Rcon.connect(ports.rcon, RCON_PASSWORD));
} catch (e) { check("the player's turn", false, String((e as Error)?.stack ?? e)); }
await stop(run);
check("the server stopped cleanly", run.ended === "status 0", run.ended);
const saved = (d: string) => { try { return readdirSync(join(dir, "world", d)).filter((f) => statSync(join(dir, "world", d, f)).size > 0).length; } catch { return 0; } };
check("the land and the player are on disk", saved("region") > 0 && saved("playerdata") > 0, `${saved("region")} region files, ${saved("playerdata")} players`);
if (was) {
  run = launch();
  try {
    if (await started(run)) await again(await Rcon.connect(ports.rcon, RCON_PASSWORD), was);
    else check("the server started again", false);
  } catch (e) { check("the player's return", false, String((e as Error)?.stack ?? e)); }
  await stop(run);
}
say(was && !failed ? "ALL HELD" : `${failed} FAILED`);
process.exit(was && !failed ? 0 : 1);
