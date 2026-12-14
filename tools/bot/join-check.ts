// join-check: start a server (a pack folder run exactly as chunks.ts runs one, or vanilla), discover its
// NeoForge channels if it has them, join N protocol bots, fly them for --seconds, then print joined/kicked/
// chunks per bot and stop everything. Exit 0 only when every bot joined, none was kicked, and every bot got chunks.
//   bun tools/bot/join-check.ts --pack atm10-8.7 --bots 20         (a pinned pack name, or an installed server folder)
//   bun tools/bot/join-check.ts --vanilla 1.21.1 --bots 1
//   bun tools/bot/join-check.ts --attach 127.0.0.1:26000 --bots 20   (bots only, against a server already up; implies NeoForge discovery,
//                                                                     unless --vanilla <mc> says it is a vanilla server)
import { parseArgs } from "node:util";
import { mkdirSync, rmSync } from "node:fs";
import { join } from "node:path";
import { Bot, discoverServerNeoforgeChannels } from "./bot.ts";
import { serializeNfChannels, deserializeNfChannels } from "./neoforge.ts";
import { harvestModsDir } from "./harvest.ts";
import { ROOT, vanilla, jdk, javaForMc } from "../lib/fetch.ts";
import { Server, freePort } from "../lib/server.ts";
import { packLaunchInfo, resolvePack, parsePackArg, home } from "../lib/pack.ts";
import { main, type Run } from "../lib/run.ts";
import type { Needs } from "../lib/machine.ts";

process.env.MCHYPER_PORTS ??= "26000-26599";

let run!: Run;
const log = (m: string) => run.log(m);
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
    java: { type: "string" }, // JDK major (default: the one Mojang ships the server's Minecraft version with)
    heap: { type: "string", default: "4G" },
    seed: { type: "string", default: "12345" },
    "keep-run": { type: "boolean", default: false },
    "no-wait": { type: "boolean", default: false },
    "channels-in": { type: "string" }, // JSON file from a previous --channels-out: skip discovery
    "channels-out": { type: "string" }, // write the learned channel set here for the swarm (--neoforge-channels)
  },
});
const N = Number(a.bots), SECONDS = Number(a.seconds);
let pack: string | undefined; // the installed server folder, once resolved
const attach = a.attach ? a.attach.split(":") : undefined;
let version = a.version ?? (a.vanilla ?? "1.21.1"); // a pack overrides this from its loader args file below
let neoforge = !!attach && !a.vanilla; // --attach is a NeoForge server unless --vanilla names it
let packLoader: string | undefined;

let server: Server | undefined;
let dir: string | undefined;
const bots: Bot[] = [];
const closeReasons = new Map<string, number>();

async function launchPack(src: string) {
  // Same install/launch as chunks.ts and bench.ts pack targets (tools/lib/pack.ts): the pack's own
  // user_jvm_args.txt and loader unix_args.txt, the whole folder hard-linked into the run dir.
  const info = await packLaunchInfo(src, { java: a.java ? Number(a.java) : undefined });
  if (info.gen !== "forceload" || !info.argsFileRel) throw new Error(`${src}: join-check needs a modern loader pack (unix_args.txt under libraries/)`);
  const d = join(ROOT, ".runs", "join-check", `${info.labelBase}-${Date.now().toString(36)}`);
  mkdirSync(d, { recursive: true });
  await info.prepare(d);
  return {
    dir: d, java: jdk(info.javaMajor), jvmArgs: info.jvmArgsBase,
    launch: [`@${info.argsFileRel}`, "nogui"], memoryMaxMb: info.memoryMaxMb, mc: info.mc, loader: info.loader,
  };
}

async function launchVanilla(mc: string) {
  const v = await vanilla(mc);
  const d = join(ROOT, ".runs", "join-check", `vanilla-${mc}-${Date.now().toString(36)}`);
  mkdirSync(d, { recursive: true });
  return { dir: d, java: jdk(a.java ? Number(a.java) : v.javaMajor), jvmArgs: [`-Xmx${a.heap}`], launch: ["-jar", v.jar, "nogui"], memoryMaxMb: 16384, mc, loader: "vanilla" as const };
}

let joined = 0, kicked = 0, ok = false;
function needsOf(): Needs {
  if (attach) return {};
  if (a.pack) {
    const p = parsePackArg(a.pack);
    return p.name ? { packs: [p.name], diskGb: 4, memGb: 12 } : { files: [{ path: home(a.pack), what: "pack server folder (--pack)", fix: "install it first, or give a pinned pack name (tools/manifest.toml [packs])" }], diskGb: 4, memGb: 12 };
  }
  return { vanilla: [version], jdks: [a.java ? Number(a.java) : javaForMc(version)], diskGb: 1, memGb: 5 };
}

await main("join-check", needsOf, async (r) => {
  run = r;
  run.defer(() => { for (const b of bots) b.close("join-check stop"); });
  run.defer(() => { if (dir && !a["keep-run"]) rmSync(dir, { recursive: true, force: true }); else if (dir) log(`kept run dir ${dir}`); });
  if (a.pack) pack = await resolvePack(a.pack, { java: a.java ? Number(a.java) : undefined });
  let host = "127.0.0.1", port: number;
  if (attach) { host = attach[0] ?? host; port = Number(attach[1]); }
  else {
    const l = pack ? await launchPack(pack) : await launchVanilla(version);
    await run.lease({ wait: !a["no-wait"] });
    if (pack) { version = a.version ?? l.mc ?? version; neoforge = l.loader === "neoforge"; packLoader = l.loader; }
    dir = l.dir;
    port = await freePort();
    server = new Server(run, {
      id: `joincheck-${Date.now().toString(36)}`, dir: l.dir, java: l.java, jvmArgs: l.jvmArgs, launch: l.launch,
      port, rconPort: port + 1, console: false, cpuQuotaPct: navigator.hardwareConcurrency * 100, memoryMaxMb: l.memoryMaxMb,
      properties: { "level-seed": a.seed, "level-type": "minecraft:normal", "spawn-protection": 0, "enforce-secure-profile": false, "max-tick-time": -1, "max-players": 500, "view-distance": 10, "simulation-distance": 10, "allow-flight": true },
    });
    log(`starting ${pack ? `pack ${pack}` : `vanilla ${version}`} on port ${port} (dir ${l.dir})`);
    const t0 = Date.now();
    await server.start();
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
      const b = new Bot({ host, port, name: `mhjoin${i}`, version, forge: packLoader === "forge", neoforge: neoforgeChannels, adhocChannels, viewDistance: 10, chunksPerTick: 25, log: i === 0 ? log : undefined });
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
  run.cause = ok ? "" : `joined ${joined}/${N}, kicked ${kicked}`;
  console.log(`join-check: joined=${joined}/${N} kicked=${kicked} chunksTotal=${chunksTotal} chunksMin=${chunksMin} seconds=${SECONDS} ${ok ? "OK" : "FAIL"}`);
  for (const b of perBot) console.log(`  ${b.name}: spawned=${b.spawned} chunks=${b.chunks}${b.closed ? ` closed=${b.closed}` : ""}`);
  if (closeReasons.size) console.log(`  close reasons: ${[...closeReasons].map(([r, n]) => `${n}x ${r}`).join("; ")}`);
  for (const b of bots) b.close("join-check stop");
  await server?.stop();
  return ok ? 0 : 1;
});
