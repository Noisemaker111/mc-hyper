// join-check: start a server (a pack folder run exactly as chunks.ts runs one, or vanilla), discover its
// NeoForge channels if it has them, join N protocol bots, fly them for --seconds, then print joined/kicked/
// chunks per bot and stop everything. Exit 0 only when every bot joined, none was kicked, and every bot got chunks.
//   bun tools/bot/join-check.ts --pack ~/.mmt/packs/atm10-8.7/server --bots 20
//   bun tools/bot/join-check.ts --vanilla 1.21.1 --bots 1
//   bun tools/bot/join-check.ts --attach 127.0.0.1:26000 --bots 20   (bots only, against a server already up; implies NeoForge discovery)
import { parseArgs } from "node:util";
import { existsSync, mkdirSync, cpSync, rmSync, readFileSync } from "node:fs";
import { join, resolve, basename } from "node:path";
import { $ } from "bun";
import { Bot, discoverServerNeoforgeChannels } from "./bot.ts";
import { serializeNfChannels, deserializeNfChannels } from "./neoforge.ts";
import { harvestModsDir } from "./harvest.ts";
import { ROOT, vanilla, jdk } from "../lib/fetch.ts";
import { Server, freePort, runCleanups } from "../lib/server.ts";
import { waitForQuietBox, releaseBox } from "../lib/launch.ts";

process.env.MCHYPER_PORTS ??= "26000-26599";

const log = (m: string) => console.error(`[join-check] ${m}`);
const { values: a } = parseArgs({
  options: {
    pack: { type: "string" },
    vanilla: { type: "string" },
    version: { type: "string" },
    attach: { type: "string" },
    bots: { type: "string", default: "20" },
    seconds: { type: "string", default: "60" },
    "join-timeout": { type: "string", default: "600" },
    "join-gap-ms": { type: "string", default: "250" },
    java: { type: "string", default: "21" },
    heap: { type: "string", default: "4G" },
    seed: { type: "string", default: "12345" },
    "keep-run": { type: "boolean", default: false },
    "no-wait": { type: "boolean", default: false },
    "channels-in": { type: "string" }, // JSON file from a previous --channels-out: skip discovery
    "channels-out": { type: "string" }, // write the learned channel set here for the swarm (--neoforge-channels)
  },
});
const home = (p: string) => resolve(p.replace(/^~(?=\/)/, process.env.HOME!));
const N = Number(a.bots), SECONDS = Number(a.seconds);
const pack = a.pack ? home(a.pack) : undefined;
const attach = a.attach ? a.attach.split(":") : undefined;
const version = a.version ?? (pack || attach ? "1.21.1" : (a.vanilla ?? "1.21.1"));
const neoforge = !!pack || !!attach;

let server: Server | undefined;
let dir: string | undefined;
const bots: Bot[] = [];
const closeReasons = new Map<string, number>();

async function launchPack(src: string) {
  const argsFile = (await $`find ${join(src, "libraries")} -name unix_args.txt`.quiet().text()).split("\n").filter((f) => /neoforge|minecraftforge/.test(f))[0];
  if (!argsFile) throw new Error(`${src}: no loader unix_args.txt under libraries/ (run the pack's installer with --installServer first)`);
  const heap = readFileSync(join(src, "user_jvm_args.txt"), "utf8").match(/-Xmx(\d+)G/i);
  const d = join(ROOT, ".runs", "join-check", `${basename(resolve(src, ".."))}-${Date.now().toString(36)}`);
  mkdirSync(d, { recursive: true });
  // Whole folder as a hard-linked tree with real config//kubejs copies, same as chunks.ts (symlinked mods/ breaks NeoForge).
  await $`cp -al ${src}/. ${d}/`.quiet();
  for (const sub of ["config", "kubejs"]) if (existsSync(join(src, sub))) { rmSync(join(d, sub), { recursive: true }); cpSync(join(src, sub), join(d, sub), { recursive: true }); }
  for (const f of ["world", "server.properties", "eula.txt", "logs", "crash-reports"]) rmSync(join(d, f), { recursive: true, force: true });
  return {
    dir: d, java: jdk(Number(a.java)), jvmArgs: [`@${join(src, "user_jvm_args.txt")}`],
    launch: [`@${argsFile.slice(src.length + 1)}`, "nogui"], memoryMaxMb: (heap ? Number(heap[1]) : 8) * 1024 + 6144,
  };
}

async function launchVanilla(mc: string) {
  const v = await vanilla(mc);
  const d = join(ROOT, ".runs", "join-check", `vanilla-${mc}-${Date.now().toString(36)}`);
  mkdirSync(d, { recursive: true });
  return { dir: d, java: jdk(v.javaMajor), jvmArgs: [`-Xmx${a.heap}`], launch: ["-jar", v.jar, "nogui"], memoryMaxMb: 16384 };
}

let joined = 0, kicked = 0, ok = false;
try {
  await waitForQuietBox(log, !!a["no-wait"] || !!attach);
  let host = "127.0.0.1", port: number;
  if (attach) { host = attach[0] ?? host; port = Number(attach[1]); }
  else {
    const l = pack ? await launchPack(pack) : await launchVanilla(version);
    dir = l.dir;
    port = await freePort();
    server = new Server({
      id: `joincheck-${Date.now().toString(36)}`, dir: l.dir, java: l.java, jvmArgs: l.jvmArgs, launch: l.launch,
      port, rconPort: port + 1, console: false, cpuQuotaPct: navigator.hardwareConcurrency * 100, memoryMaxMb: l.memoryMaxMb,
      properties: { "level-seed": a.seed, "level-type": "minecraft:normal", "spawn-protection": 0, "enforce-secure-profile": false, "max-tick-time": -1, "max-players": 500, "view-distance": 10, "simulation-distance": 10, "allow-flight": true },
    });
    log(`starting ${pack ? `pack ${pack}` : `vanilla ${version}`} on port ${port} (dir ${l.dir})`);
    const t0 = Date.now();
    await server.start(40 * 60_000);
    log(`server ready in ${((Date.now() - t0) / 1000).toFixed(1)} s`);
  }

  const adhocChannels: string[] = [];
  const channelsIn = a["channels-in"] ? await Bun.file(a["channels-in"]).json() : undefined;
  const candidates = pack && !channelsIn ? harvestModsDir(join(pack, "mods")) : undefined;
  if (candidates) log(`harvested ${candidates.length} candidate channels from ${join(pack!, "mods")}`);
  const neoforgeChannels = channelsIn ? deserializeNfChannels(channelsIn.channels)
    : neoforge ? await discoverServerNeoforgeChannels(host, port, version, log, candidates) : undefined;
  if (channelsIn?.adhoc) adhocChannels.push(...channelsIn.adhoc);
  if (neoforgeChannels) log(`neoforge channels declared: ${[...neoforgeChannels.values()].reduce((n, m) => n + m.size, 0)}`);

  // Some mods send configuration payloads on optional channels a real client declares but negotiation
  // never reveals (they are dropped silently when undeclared). The server then throws "Payload X may
  // not be sent to the client" and that config task hangs. When our own server's log names X, register
  // it ad-hoc on the next attempt (minecraft:register) and reconnect; the payload then flows and the
  // task finishes itself. Each attempt is bounded: every bot joined-or-closed, a blocked-channel log
  // line, or 3 minutes without any progress (spawn/close/packet) ends it non-zero.
  const blockedCounts = () => {
    const counts = new Map<string, number>();
    if (server) for (const line of server.logLines) {
      const m = line.match(/Payload ([a-z0-9_.-]+:[a-z0-9_./-]+) may not be sent to the client/);
      if (m) counts.set(m[1], (counts.get(m[1]) ?? 0) + 1);
    }
    return counts;
  };
  const saveChannels = async () => {
    if (a["channels-out"] && neoforgeChannels) await Bun.write(a["channels-out"], JSON.stringify({ channels: serializeNfChannels(neoforgeChannels), adhoc: adhocChannels }));
  };
  await saveChannels();
  for (let attempt = 0; ; attempt++) {
    bots.length = 0;
    for (let i = 0; i < N; i++) {
      const b = new Bot({ host, port, name: `mhjoin${i}`, version, neoforge: neoforgeChannels, adhocChannels, viewDistance: 10, chunksPerTick: 25, log: i === 0 ? log : undefined });
      b.onClose = (reason) => { if (reason !== "join-check stop") closeReasons.set(reason, (closeReasons.get(reason) ?? 0) + 1); };
      bots.push(b);
      b.start().catch((e) => { log(`${b.o.name} connect failed: ${e.message}`); b.close(`connect failed: ${e.message}`); });
      await Bun.sleep(Number(a["join-gap-ms"]));
    }
    const tStart = Date.now();
    const startCounts = blockedCounts();
    const freshBlocked = () => {
      for (const [id, n] of blockedCounts()) if (n > (startCounts.get(id) ?? 0)) return id;
      return undefined;
    };
    let lastProgress = tStart, lastPackets = -1, outcome = "timeout";
    while (true) {
      const packets = bots.reduce((n, b) => n + b.stats.packetsIn, 0);
      if (packets !== lastPackets) { lastPackets = packets; lastProgress = Date.now(); }
      if (bots.every((b) => b.spawned || b.closed)) { outcome = bots.every((b) => b.spawned) ? "spawned" : "closed"; break; }
      const blocked = neoforge && freshBlocked();
      if (blocked) { outcome = `blocked:${blocked}`; break; }
      if (Date.now() - lastProgress > 180_000) { outcome = "no-progress"; break; }
      if (Date.now() - tStart > Number(a["join-timeout"]) * 1000) { outcome = "timeout"; break; }
      await Bun.sleep(250); // watch-run: ok (polls bot spawn/close state, packet progress and the server log; the bot has no join-complete event)
    }
    log(`join attempt ${attempt + 1}: ${outcome} (spawned ${bots.filter((b) => b.spawned).length}/${N}, adhoc ${adhocChannels.length})`);
    if (outcome === "spawned") break;
    const channel = outcome.startsWith("blocked:") ? outcome.slice("blocked:".length) : freshBlocked();
    if (!channel || attempt >= 24) break;
    if (adhocChannels.includes(channel)) { log(`server still cannot send ${channel} despite ad-hoc registration; not retrying`); break; }
    adhocChannels.push(channel);
    log(`server cannot send ${channel} yet; registering it ad-hoc and reconnecting`);
    await saveChannels();
    for (const b of bots) b.close("join-check stop");
    await Bun.sleep(500); // watch-run: ok (settle: let the server process the disconnects before the same names reconnect)
  }

  // Fly circles around each bot's spawn point so chunk streaming is exercised for the whole window.
  const flyers = bots.filter((b) => b.spawned && !b.closed).map((b) => ({ b, x: b.x, y: Math.max(b.y + 30, 320), z: b.z, r: 48, th: Math.atan2(0, 1) }));
  const tFly = performance.now();
  const mover = setInterval(() => {
    const t = (performance.now() - tFly) / 50; // ticks
    for (const f of flyers) {
      const th = t * (0.5 / f.r);
      f.b.moveTo(f.x + f.r * Math.cos(th), f.y, f.z + f.r * Math.sin(th), (th * 180) / Math.PI);
    }
  }, 50);
  await Bun.sleep(SECONDS * 1000);
  clearInterval(mover);

  joined = bots.filter((b) => b.spawned).length;
  kicked = bots.filter((b) => b.closed && b.closeReason !== "join-check stop").length;
  const perBot = bots.map((b) => ({ name: b.o.name, spawned: b.spawned, chunks: b.stats.chunks, closed: b.closed ? b.closeReason : "" }));
  const chunksTotal = perBot.reduce((n, b) => n + b.chunks, 0);
  const chunksMin = perBot.length ? Math.min(...perBot.map((b) => b.chunks)) : 0;
  ok = joined === N && kicked === 0 && perBot.every((b) => b.chunks > 0);
  console.log(`join-check: joined=${joined}/${N} kicked=${kicked} chunksTotal=${chunksTotal} chunksMin=${chunksMin} seconds=${SECONDS} ${ok ? "OK" : "FAIL"}`);
  for (const b of perBot) console.log(`  ${b.name}: spawned=${b.spawned} chunks=${b.chunks}${b.closed ? ` closed=${b.closed}` : ""}`);
  if (closeReasons.size) console.log(`  close reasons: ${[...closeReasons].map(([r, n]) => `${n}x ${r}`).join("; ")}`);
} catch (e: any) {
  console.error(`join-check failed: ${e.stack ?? e}`);
  if (server && dir) console.error(`server log: ${join(dir, "console.log")}`);
} finally {
  for (const b of bots) b.close("join-check stop");
  await server?.stop().catch(() => {});
  await runCleanups();
  releaseBox();
  if (dir && !a["keep-run"]) rmSync(dir, { recursive: true, force: true });
  else if (dir) console.error(`kept run dir ${dir}`);
}
process.exit(ok ? 0 : 1);
