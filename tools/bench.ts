// bench.ts: stock vs MC Hyper on real Minecraft servers with real protocol bots. One JSONL per run in results/.
//   bun tools/bench.ts run --target vanilla-1.21.1 --scenario heavy [--agent mc-hyper.jar] [--jvm-arg X]... [--profile] [--tag T]
//   bun tools/bench.ts run --target pack:~/.mmt/packs/<pack>/server --scenario load   (any installed pack folder, as chunks.ts runs one)
//   bun tools/bench.ts run --target pack:<name>=<server-files zip url> --scenario heavy   (downloaded/installed once)
//   bun tools/bench.ts ab --target T --scenario S --repeat 3 [--a-agent J] [--b-agent J] [--b-jvm-arg X]...  (both sides at the same moment, so they share the machine's load)
//   bun tools/bench.ts report [results/<file>.jsonl] [--vs results/<other>.jsonl]
//   bun tools/bench.ts template --target T --scenario S        (pregenerate the world all runs of that layout copy)
//   bun tools/bench.ts run --target pack:atm10-8.7 --scenario lived-in [--base pipes=4000,drawers=1700,...]
//     (a built base with scripted player actions: tools/base/, docs/real-lag.md "Lived-in base"; every size is a knob)
// Every JVM and bot process is a child of the run (tools/lib/run.ts): a capped systemd scope where the machine has one,
// a process group elsewhere, stopped by the one stop sequence on success, failure and Ctrl-C. A run that fails still
// writes its results file, with status and cause in the run line.
import { parseArgs } from "node:util";
import { copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, statSync, writeFileSync, rmSync } from "node:fs";
import { createHash } from "node:crypto";
import { join, basename, dirname, resolve } from "node:path";
import { TARGETS, SCENARIOS, resolveTarget, type Target, type Scenario } from "./targets.ts";
import { ROOT, CACHE, asyncProfiler, netswapAgent, javaForMc } from "./lib/fetch.ts";
import { prepareServer, startServer as startServerIn, detachStrace, type Prepared } from "./lib/launch.ts";
import { threadIo, summary, boxCpu, loadavg, mean, stdev } from "./lib/stats.ts";
import { readNbtFile } from "./lib/nbt.ts";
import { CAPTURE_TICKS, VIEW, layoutKey, baseArea, forceloadCmds, waitLoaded, writeDatapack, copyWorld, templateDir, hasTemplate } from "./lib/world.ts";
import { summariseProfile } from "./lib/profile.ts";
import { main, causeOf, gitHead, type Run, type Child } from "./lib/run.ts";
import { RESULTS, machine, type Needs } from "./lib/machine.ts";
import { parsePackArg, home } from "./lib/pack.ts";
import { exec } from "./lib/proc.ts";
import type { Server } from "./lib/server.ts";
import { planBase, withOverrides, FITS_NOWHERE, type BasePlan } from "./base/plan.ts";
import { buildBase, checkIds } from "./base/build.ts";
import { startActions, actionCosts } from "./base/actions.ts";

const RUNS = join(ROOT, ".runs", "runs");
/** Results are committed to a public repo: no home folder in them. */
const noHome = (text: string) => text.replaceAll(process.env.HOME + "/", "~/");
let run!: Run;
const log = (m: string) => run.log(m);

const { values: a, positionals } = parseArgs({
  allowPositionals: true,
  options: {
    target: { type: "string", default: "vanilla-1.21.1" },
    scenario: { type: "string", default: "heavy" },
    heap: { type: "string" }, // MB, overrides a vanilla target's heap (recorded as meta.heapMb); for smoke checks on small runners, never for baselines
    agent: { type: "string" },
    "jvm-arg": { type: "string", multiple: true, default: [] },
    "a-agent": { type: "string" },
    "a-jvm-arg": { type: "string", multiple: true, default: [] },
    "b-agent": { type: "string" },
    "b-jvm-arg": { type: "string", multiple: true, default: [] },
    "a-name": { type: "string", default: "stock" },
    "b-name": { type: "string", default: "hyper" },
    repeat: { type: "string", default: "1" },
    profile: { type: "boolean", default: false },
    capture: { type: "boolean", default: false },
    tag: { type: "string", default: "" },
    vs: { type: "string" },
    "server-cpus": { type: "string", default: "4" },
    "bot-cpus": { type: "string", default: "1.5" },
    "keep-run": { type: "boolean", default: false },
    strace: { type: "boolean", default: false },
    "measure-s": { type: "string" },
    "no-wait": { type: "boolean", default: false },
    java: { type: "string" }, // pack targets only: JDK major (default: the pack resolves its own)
    "fresh-channels": { type: "boolean", default: false }, // pack targets only: ignore the cached NeoForge channel set and re-learn it
    base: { type: "string" }, // lived-in scenarios: size knobs over the scenario's base, e.g. pipes=4000,drawers=1700,everyS=5
  },
});

interface Variant { name: string; agent?: string; jvmArgs: string[] }

const serverDirFor = (id: string) => join(RUNS, id);
const waitForQuietBox = () => run.lease({ wait: !a["no-wait"] });
const startServer = (id: string, t: Target, prep: Prepared, dir: string, extraJvm: string[], probeOut: string) =>
  startServerIn(run, { id, t, prep, dir, extraJvm, probeOut, cpus: Number(a["server-cpus"]), strace: a.strace ? join(dir, "strace.txt") : undefined,
    // A pack's own generation-relevant properties (level-type, difficulty, ...) come first; the bench's fixed
    // measurement properties (view/simulation distance, chunk writes, ...) always win over them.
    properties: { ...(prep.packProps ?? {}), "allow-flight": true, "view-distance": VIEW, "simulation-distance": VIEW, "sync-chunk-writes": false, "network-compression-threshold": 256, "rate-limit": 0 } });

/** Bot swarm in its own scope; "go"/"stop" go over its stdin. */
interface SwarmOpts { channelsFile?: string; adhocChannels?: string[]; packDir?: string }

function swarmWithStdin(id: string, t: Target, s: Scenario, port: number, out: string, count: number, speed?: number, o: SwarmOpts = {}) {
  const plan = { groups: s.groups, flyY: s.flyY, speed: speed ?? s.speed, radii: s.radii, steps: s.steps, away: s.away };
  const planFile = out.replace(/\.jsonl$/, ".plan.json");
  writeFileSync(planFile, JSON.stringify(plan));
  // Loader handshake and (NeoForge) channel negotiation, reusing the learned set when one is cached for this pack.
  const loaderArgs = t.loader === "neoforge"
    ? o.channelsFile ? ["--neoforge-channels", o.channelsFile] : ["--neoforge", ...(o.packDir ? ["--pack-dir", o.packDir] : [])]
    : t.loader === "forge" ? ["--forge"] : [];
  const adhoc = [...new Set(o.adhocChannels ?? [])];
  const argv = [process.execPath, join(ROOT, "tools", "bot", "swarm.ts"), "--port", String(port), "--version", t.protocol, ...loaderArgs, ...(adhoc.length ? ["--adhoc-channels", adhoc.join(",")] : []),
    // NeoForge configuration (registry sync per bot) is seconds of main-thread work per join; staggering joins
    // keeps the server's keepalive timeout from dropping bots that queued behind it. The swarm also reconnects drops.
    ...(t.loader === "neoforge" ? ["--join-gap-ms", "500"] : []),
    "--count", String(count), "--plan", planFile, "--out", out, "--view", String(VIEW)];
  const child: Child = run.spawn(`bots-${id.slice(-24)}`, argv, { cwd: ROOT, stdin: "pipe", stopLine: "stop", cpuQuotaPct: Math.round(Number(a["bot-cpus"]) * 100), memoryMaxMb: 4096, logFile: out.replace(/\.jsonl$/, ".swarm.log") });
  const told = new Map<string, ((m: any) => void)[]>();
  // the swarm prints {"event":"spawned",...} on stdout once every bot joined; its own log lines go to stderr
  const spawned = new Promise<any>((res, rej) => {
    child.onLine = (line) => { if (line.startsWith("{")) { try { const m = JSON.parse(line); if (m.event === "spawned") res(m); else told.get(m.event)?.shift()?.(m); } catch {} } };
    child.exited.then(() => rej(new Error(`swarm exited before all bots spawned: ${child.describeExit()}`)));
  });
  spawned.catch(() => {});
  return {
    child, spawned,
    go: () => child.write(["go"]),
    placed: () => child.write(["placed"]),
    /** The next line of this event the swarm prints. */
    next: (event: string) => new Promise<any>((res, rej) => { told.set(event, [...(told.get(event) ?? []), res]); child.exited.then(() => rej(new Error(`the bots ended before "${event}": ${child.describeExit()}`))); }),
    // The bots have nothing to save: their packets and logs never count as progress, so a swarm that ignores "stop"
    // (Super-Heavy ATM10 run, 2026-12-14: 36 silent minutes after warm-up) gets SIGTERM, then SIGKILL, 5 s apart.
    stop: async () => { await child.stop({ stallS: 5, progress: false }); },
  };
}

async function placeBots(rcon: any, spawnedMsg: any) {
  await rcon.cmd("gamemode creative @a");
  for (const b of spawnedMsg.bots) if (b.ok) await rcon.cmd(`tp ${b.name} ${b.x.toFixed(2)} ${b.y} ${b.z.toFixed(2)}`);
}

/** The scenario's lived-in base, planned at its first group's centre; undefined for scenarios without one. */
const basePlan = (s: Scenario): BasePlan | undefined => s.base ? planBase(s.base, { x: s.groups[0].cx, z: s.groups[0].cz }) : undefined;
/** Fails before any server starts when the target's jars lack a block or item the base uses (fails closed, by id). */
function checkBaseIds(t: Target, prep: Prepared, plan?: BasePlan) {
  if (!plan) return;
  const modsDir = t.packSrc ? join(t.packSrc, "mods") : prep.mods.length ? dirname(prep.mods[0]) : join(ROOT, ".runs", "no-mods");
  checkIds(plan, modsDir);
}

async function ensureTemplate(t: Target, s: Scenario, prep: Prepared): Promise<string> {
  if (s.base) return ensureBaseTemplate(t, s, prep);
  const key = layoutKey(t, s);
  const dir = templateDir(CACHE, key);
  if (hasTemplate(dir)) return dir;
  log(`pregenerating template world ${key} (one time per target/seed/layout)`);
  await waitForQuietBox();
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  if (prep.prepareDir) await prep.prepareDir(dir); // pack target: the template server is the pack itself, in this dir
  const id = `tmpl-${t.id}-${Date.now().toString(36)}`;
  const s0 = await startServer(id, t, prep, dir, [], join(dir, "probe.jsonl"));
  try {
    const rcon = s0.rcon!;
    for (const g of s.groups) {
      const area = baseArea(s, g);
      for (const c of forceloadCmds(area, "add")) log(`  ${c}: ${await rcon.cmd(c)}`);
      await waitLoaded(s0, area, log);
      for (const c of forceloadCmds(area, "remove")) await rcon.cmd(c);
      log(`  base ${g.cx},${g.cz} generated`);
    }
    await rcon.cmd("save-all flush");
  } finally {
    await s0.stop();
  }
  return finishTemplate(dir, prep);
}

/** Keeps only the template's world (a pack template dir held a whole hard-linked pack copy just to boot once; removing
 * hard links cannot touch the installed pack's files) and marks it ready. */
function finishTemplate(dir: string, prep: Prepared) {
  for (const f of ["probe.jsonl", "console.log", "logs", "crash-reports"]) rmSync(join(dir, f), { recursive: true, force: true });
  if (prep.prepareDir) for (const f of readdirSync(dir)) if (f !== "world" && f !== "base.json") rmSync(join(dir, f), { recursive: true, force: true });
  writeFileSync(join(dir, "READY"), new Date().toISOString());
  return dir;
}

/** A lived-in base's template: the layout's terrain template (cached on its own, so a base that fails its proof is
 * rebuilt on a copy instead of regenerating ~1,400 ATM10 chunks), with the base built, force-loaded for good (forced
 * chunks are saved with the world), run and proven. Keyed by the build's sizes, not the action timing. */
async function ensureBaseTemplate(t: Target, s: Scenario, prep: Prepared): Promise<string> {
  const { actions: _, ...build } = s.base!;
  const key = `${layoutKey(t, s)}-base-${createHash("sha1").update(JSON.stringify(build)).digest("hex").slice(0, 8)}`;
  const dir = templateDir(CACHE, key);
  if (hasTemplate(dir)) return dir;
  const plan = basePlan(s)!;
  checkBaseIds(t, prep, plan);
  const terrain = await ensureTemplate(t, { ...s, base: undefined }, prep);
  log(`building the lived-in base into template ${key} (${JSON.stringify(build)})`);
  await waitForQuietBox();
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  if (prep.prepareDir) await prep.prepareDir(dir);
  copyWorld(join(terrain, "world"), join(dir, "world"));
  const s0 = await startServer(`tmpl-${t.id}-${Date.now().toString(36)}`, t, prep, dir, [], join(dir, "probe.jsonl"));
  try {
    const proof = await buildBase(s0, plan, log);
    await s0.rcon!.cmd("save-all flush");
    writeFileSync(join(dir, "base.json"), JSON.stringify({ spec: build, proof, at: new Date().toISOString(), git: gitHead() }) + "\n");
  } finally {
    await s0.stop();
  }
  return finishTemplate(dir, prep);
}


/** Server-log counts of "Payload X may not be sent to the client" lines (the join-check adhoc-channel signal). */
function blockedPayloadCounts(server: any): Map<string, number> {
  const counts = new Map<string, number>();
  for (const line of server.logLines) {
    const m = String(line).match(/Payload ([a-z0-9_.-]+:[a-z0-9_./-]+) may not be sent to the client/);
    if (m) counts.set(m[1], (counts.get(m[1]) ?? 0) + 1);
  }
  return counts;
}

/** Where a pack's learned NeoForge channel set is cached, keyed by the pack's mod jars (names + sizes): bots
 * re-learn once per pack contents, then every later run declares the cached set instead of re-negotiating. */
function neoforgeChannelsCacheFile(t: Target): string | undefined {
  if (t.loader !== "neoforge" || !t.packSrc) return undefined;
  const modsDir = join(t.packSrc, "mods");
  const mods = existsSync(modsDir) ? readdirSync(modsDir).filter((f) => f.endsWith(".jar")).sort().map((f) => `${f}:${statSync(join(modsDir, f)).size}`).join("\n") : "";
  const h = createHash("sha1").update([t.mc, t.packSrc, mods].join("\n")).digest("hex").slice(0, 10);
  return join(CACHE, "pack-channels", `${t.id}-${h}.json`);
}

/** Spawns the bot swarm, learning a NeoForge pack's channels on the way when none are cached: the swarm discovers
 * the negotiated set (harvesting candidates from the pack's jars), and if the server log then names a payload it
 * cannot send to an undeclared channel, that channel joins the ad-hoc set and the swarm reconnects — the same
 * loop join-check runs, driven here off the live server's log. The full learned set is cached for the next run. */
async function spawnSwarmWithLearning(id: string, t: Target, s: Scenario, port: number, server: Server, botsOut: string) {
  const cacheFile = neoforgeChannelsCacheFile(t);
  const readCache = () => { try { return cacheFile && existsSync(cacheFile) ? JSON.parse(readFileSync(cacheFile, "utf8")) : undefined; } catch { return undefined; } };
  let channelsFile = cacheFile && !a["fresh-channels"] ? readCache() && cacheFile : undefined;
  let adhoc: string[] = channelsFile ? [...(readCache()?.adhoc ?? [])] : [];
  for (let attempt = 0; ; attempt++) {
    const swarm = swarmWithStdin(id, t, s, port, botsOut, s.bots, undefined, { channelsFile, adhocChannels: adhoc, packDir: t.packSrc });
    if (t.loader !== "neoforge") {
      try {
        const msg = await swarm.spawned;
        return { swarm, msg };
      } catch (e) { await swarm.stop().catch(() => {}); throw e; }
    }
    const baseCounts = blockedPayloadCounts(server);
    let settled = false;
    const outcome = await Promise.race([
      swarm.spawned.then((msg) => { settled = true; return { kind: "spawned" as const, msg }; }, (e) => { settled = true; return { kind: "error" as const, e }; }),
      (async () => {
        while (!settled) {
          for (const [channel, n] of blockedPayloadCounts(server)) if (n > (baseCounts.get(channel) ?? 0) && !adhoc.includes(channel)) return { kind: "blocked" as const, channel };
          await Promise.race([Bun.sleep(250), server.child!.died()]); // watch-run: ok (polls the server log tail; the swarm has no event for a blocked channel)
        }
        return { kind: "blocked" as const, channel: "" };
      })(),
    ]);
    if (outcome.kind === "error") { await swarm.stop().catch(() => {}); throw outcome.e; }
    if (outcome.kind === "blocked") {
      if (!outcome.channel || attempt >= 24) { await swarm.stop().catch(() => {}); throw new Error(`NeoForge bots never spawned (attempt ${attempt + 1}, adhoc: ${adhoc.join(", ") || "none"})`); }
      adhoc.push(outcome.channel);
      log(`server cannot send ${outcome.channel} to the bots yet; registering it ad-hoc and reconnecting`);
      await swarm.stop();
      await Bun.sleep(500); // watch-run: ok (settle: let the server process the disconnects before the same names reconnect)
      continue;
    }
    const msg = outcome.msg;
    if (cacheFile) {
      const channels = msg.neoforge ?? (channelsFile ? readCache()?.channels : undefined);
      if (channels) {
        mkdirSync(join(CACHE, "pack-channels"), { recursive: true });
        writeFileSync(cacheFile, JSON.stringify({ channels, adhoc: [...new Set(adhoc)] }));
        log(`cached NeoForge channels for ${t.id} -> ${cacheFile} (${adhoc.length} ad-hoc)`);
      }
    }
    return { swarm, msg };
  }
}

interface RunOpts { leased?: boolean; t: Target; s: Scenario; v: Variant; tag: string; profile: boolean; group?: string; rep?: number; pair?: Pair }

/** Where the two sides of a pair wait for each other, so both are measured under the same load. */
class Pair {
  private waits = new Map<string, { n: number; all: PromiseWithResolvers<void> }>();
  constructor(private sides: number) {}
  meet(where: string) {
    let w = this.waits.get(where);
    if (!w) this.waits.set(where, w = { n: 0, all: Promise.withResolvers<void>() });
    if (++w.n >= this.sides) w.all.resolve();
    return w.all.promise;
  }
  /** A side failed: the other must not wait for it. */
  leave() { this.sides = 1; for (const w of this.waits.values()) w.all.resolve(); }
}

/** Copies a `-javaagent` value's jar (and libmchyper.so beside it, which the agent loads from its own folder) into the
 * run dir, so rebuilding the agent mid-run cannot swap the classes under a live server (agent-atm10 lost a Super-Heavy
 * run to NoClassDefFoundError that way), and records the jar's sha256. Options after `=` are kept. */
function snapshotAgent(value: string, dir: string) {
  const m = value.match(/^(.*?\.jar)(=.*)?$/);
  if (!m) throw new Error(`agent ${value} is not a .jar path`);
  const src = resolve(m[1]);
  if (!existsSync(src)) throw new Error(`agent jar ${src} does not exist`);
  const into = join(dir, "agent");
  mkdirSync(into, { recursive: true });
  const jar = join(into, basename(src));
  copyFileSync(src, jar);
  const lib = join(dirname(src), "libmchyper.so");
  if (existsSync(lib)) copyFileSync(lib, join(into, "libmchyper.so"));
  let opts = m[2] ?? "";
  opts = opts.replace(/([=,])map=([^,]+)/, (_all, sep, p) => {
    const abs = resolve(p);
    if (!existsSync(abs)) throw new Error(`server map ${abs} does not exist`);
    const dst = join(into, basename(abs));
    copyFileSync(abs, dst);
    return `${sep}map=${dst}`;
  });
  return { jar, arg: jar + opts, sha256: createHash("sha256").update(readFileSync(jar)).digest("hex") };
}

async function runOnce(o: RunOpts) {
  const { t, s, v } = o;
  const prep = await prepareServer(t);
  const plan = basePlan(s);
  checkBaseIds(t, prep, plan);
  const tmpl = await ensureTemplate(t, s, prep);
  const baseBuilt = plan ? JSON.parse(readFileSync(join(tmpl, "base.json"), "utf8")) : null;
  if (!o.leased) await waitForQuietBox();
  const stamp = new Date().toISOString().replace(/[-:]/g, "").replace(/\..*/, "").replace("T", "-");
  const id = `${stamp}-${t.id}-${s.id}-${v.name}${o.profile ? "-prof" : ""}`;
  const dir = serverDirFor(id);
  mkdirSync(dir, { recursive: true });
  // Pack targets: the run dir is a hard-linked copy of the whole pack, populated before the template world lands
  // in it (the pack copy itself carries no world — prepareDir removes any it shipped with).
  if (prep.prepareDir) await prep.prepareDir(dir);
  copyWorld(join(tmpl, "world"), join(dir, "world"));
  writeDatapack(join(dir, "world"), s);
  const probeOut = join(dir, "probe.jsonl"), botsOut = join(dir, "bots.jsonl");
  const agent = v.agent ? snapshotAgent(v.agent, dir) : null;
  const extra = [...(agent ? [`-javaagent:${agent.arg}`] : []), ...v.jvmArgs];
  log(`run ${id}: ${s.bots} bots, ${s.entitiesPerGroup * s.groups.length} summoned entities, ${s.warmupS}s warmup + ${s.measureS}s measure`);
  const startedAt = Date.now();
  const result: any = { meta: null, windows: [], summary: null };
  const baseMeta = { type: "run", id, target: t.id, targetSpec: t.pack ? `pack:${t.pack}` : t.id, mc: t.mc, loader: t.loader, scenario: s.id, ...(s.base ? { base: s.base, baseBuilt } : {}), variant: v.name, agent: agent ? basename(agent.jar) : null, agentSha256: agent?.sha256 ?? null, jvmArgs: v.jvmArgs, tag: o.tag, group: o.group ?? null, rep: o.rep ?? null, profiled: o.profile, startedAt: new Date(startedAt).toISOString() };
  let server: Server | undefined;
  let swarm: ReturnType<typeof swarmWithStdin> | null = null;
  let captureFrom = "";
  let click: ((x: number, y: number, z: number, face: number) => void) | undefined;
  let actions: ReturnType<typeof startActions> | null = null;
  try {
  server = await startServer(id, t, prep, dir, extra, probeOut);
  const bootMs = Date.now() - startedAt;
  const rcon = server.rcon!;
    let spawnedOk = 0;
    if (s.bots > 0) {
      const spawned = await spawnSwarmWithLearning(id, t, s, server.spec.port, server, botsOut);
      swarm = spawned.swarm;
      const msg = spawned.msg;
      spawnedOk = msg.bots.filter((b: any) => b.ok).length;
      if (spawnedOk < s.bots) log(`only ${spawnedOk}/${s.bots} bots joined: ${msg.bots.filter((b: any) => !b.ok).slice(0, 3).map((b: any) => b.reason).join(" | ")}`);
      if (spawnedOk === 0) throw new Error("no bot could join");
      if (s.steps && spawnedOk < s.bots) throw new Error("the two sides are compared step by step, so every bot must be in");
      await placeBots(rcon, msg);
      // the base's player: the first bot leaves its circle, stands at the storage controller's face holding an item that
      // fits in no drawer, and right-clicks it when its turn comes
      const clicker = msg.bots.find((b: any) => b.ok)?.name;
      if (plan && plan.spec.drawers > 0 && clicker) {
        const sw = swarm!, c = plan.geo.clickerAt;
        sw.child.write([`park ${clicker}`]);
        log(`  ${clicker} -> controller: ${(await rcon.cmd(`tp ${clicker} ${c.x} ${c.y} ${c.z}`)).trim()}; ${(await rcon.cmd(`give ${clicker} ${FITS_NOWHERE} 64`)).trim()}`);
        click = (x, y, z, face) => sw.child.write([`click ${clicker} ${x} ${y} ${z} ${face}`]);
      }
    }
    for (const [k, v] of Object.entries(s.gamerules ?? {})) await rcon.cmd(`gamerule ${k} ${v}`);
    if (s.entitiesPerGroup > 0 || s.farm) {
      for (const g of s.groups) {
        const area = { x0: (g.cx - 96) >> 4, z0: (g.cz - 96) >> 4, x1: (g.cx + 96) >> 4, z1: (g.cz + 96) >> 4 };
        for (const c of forceloadCmds(area, "add")) await rcon.cmd(c);
        await waitLoaded(server, area, log);
        const r = await rcon.cmd(`execute positioned ${g.cx} 0 ${g.cz} run function mchyper:spawn`);
        log(`  base ${g.cx},${g.cz}: ${r.trim() || "spawned"}`);
        for (const c of forceloadCmds(area, "remove")) await rcon.cmd(c);
      }
    }
    const entStart = Number((await rcon.cmd("execute if entity @e")).match(/(\d+)/)?.[1] ?? NaN);
    log(`entities after setup: ${entStart}`);
    let work: { before: any; after?: any } | null = null, measured: Promise<any> | null = null;
    if (s.steps && swarm) {
      const area = baseArea(s, s.groups[0]);
      for (const c of forceloadCmds(area, "add")) await rcon.cmd(c);
      await waitLoaded(server, area, log);
      const settled = swarm.next("settled");
      swarm.placed();
      const at = await Promise.race([settled, server.child!.died()]);
      log(`every bot has its chunks (${at.chunks} sent)`);
      await o.pair?.meet("settled");
      const warm = swarm.next("step");
      swarm.go();
      work = { before: await Promise.race([warm, server.child!.died()]) };
      measured = swarm.next("step");
    } else {
      swarm?.go();
      log(`warmup ${s.warmupS}s`);
      await Promise.race([Bun.sleep(s.warmupS * 1000), server.child!.died()]);
    }

    const measureS = Number(a["measure-s"] ?? s.measureS);
    const srvChild = server.child!, botsChild = swarm?.child;
    const c0 = { srv: srvChild.cpuUs(), bots: botsChild ? botsChild.cpuUs() : 0, box: boxCpu(), wall: performance.now() };
    const t0 = Date.now();
    const io0 = threadIo(server.pid);
    let profFile = "";
    let prof: Promise<any> | null = null;
    if (o.profile) {
      const ap = await asyncProfiler();
      profFile = join(dir, "profile.collapsed");
      const how = ["-e", "itimer", "-i", "1ms", "--sig", "-t"], into = ["-o", "collapsed", "-f", profFile, String(server.pid)];
      if (measured) {
        await exec([ap.bin, "start", ...how, String(server.pid)], { allowFail: true });
        prof = measured.then(() => exec([ap.bin, "stop", ...into], { allowFail: true }));
      } else prof = exec([ap.bin, ...how, "-d", String(measureS), ...into], { allowFail: true });
    }
    if (plan) actions = startActions({ server, plan, click, log });
    const windows: any[] = [];
    const loads: number[] = [];
    const wS = 10;
    let prev = c0;
    measured?.then((m) => { work!.after = m; }, () => {});
    for (let w = 0; measured ? !work!.after : w < measureS / wS; w++) {
      await Promise.race([Bun.sleep(wS * 1000), srvChild.died(), ...(measured ? [measured] : [])]);
      const c = { srv: srvChild.cpuUs(), bots: botsChild ? botsChild.cpuUs() : 0, box: boxCpu(), wall: performance.now() };
      const wallUs = (c.wall - prev.wall) * 1000;
      const boxPct = (100 * (c.box.busy - prev.box.busy)) / (c.box.total - prev.box.total) * run.machine.cores; // in cores*100
      const srvPct = (100 * (c.srv - prev.srv)) / wallUs, botsPct = (100 * (c.bots - prev.bots)) / wallUs;
      loads.push(loadavg());
      windows.push({ t: Math.round((Date.now() - t0) / 1000), serverCpuPct: +srvPct.toFixed(1), botsCpuPct: +botsPct.toFixed(1), boxCpuPct: +boxPct.toFixed(1), otherCpuPct: +(boxPct - srvPct - botsPct).toFixed(1), load1: loads.at(-1), serverRssMb: Math.round(srvChild.memBytes() / 2 ** 20) });
      prev = c;
    }
    const t1 = Date.now();
    const io1 = threadIo(server.pid);
    const actionEvents = actions ? await actions.stop() : [];
    actions = null;
    // The profiler was told to run measureS; it gets one more minute to write its file, then the run goes on without it.
    if (prof) {
      log("measured; collecting the profile");
      const done = await Promise.race([prof.then(() => true), server.child!.died().then(() => true), Bun.sleep(60_000).then(() => false)]); // watch-run: ok (bound past the profiler's own -d duration, not a settle wait)
      if (!done) { log("  the profiler did not finish a minute past its duration; going on without a profile"); profFile = ""; }
    }
    if (measured) await o.pair?.meet("measured"); // the side that is done keeps the load up until the other is
    if (swarm) log("stopping the bots");
    if (a.capture) {
      await rcon.cmd("function mchyper:cap_start");
      for (let i = 0; i < 600 && !/passed/.test(await rcon.cmd(`execute if data storage mchyper:cap t${CAPTURE_TICKS - 1}`)); i++) await Bun.sleep(100);
      await rcon.cmd("save-all flush");
      captureFrom = join(dir, "world", "data", "command_storage_mchyper.dat");
    }
    // Stop the bots before the end-of-run queries: at Super-Heavy their movement packets can keep the main
    // thread's task queue ahead of RCON for minutes on a collapsed stock server, which would hang the run
    // after it has already measured. The queries also time out (recorded as NaN) rather than hang if the
    // queue does not drain.
    if (swarm) { await swarm.stop(); swarm = null; }
    const rconEnd = async (cmd: string) => {
      try { return await Promise.race([rcon.cmd(cmd), Bun.sleep(120_000).then(() => { throw new Error("timeout"); })]); } // watch-run: ok (timeout bound on the RCON reply event above, not a settle wait)
      catch { log(`  end-of-run query timed out: ${cmd}`); return ""; }
    };
    const entEnd = Number((await rconEnd("execute if entity @e")).match(/(\d+)/)?.[1] ?? NaN);
    const players = (await rconEnd("list")).match(/There are (\d+)/)?.[1];
    const baseEnd = plan ? {
      entities: Number((await rconEnd(`execute if entity @e[tag=${plan.geo.tag}]`)).match(/(\d+)/)?.[1] ?? NaN),
      items: Number((await rconEnd(`execute if entity @e[type=minecraft:item,tag=${plan.geo.tag}]`)).match(/(\d+)/)?.[1] ?? NaN),
    } : null;

    // ---- summarise ----
    const probeLines = readFileSync(probeOut, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l));
    const inWin = probeLines.filter((p) => p.ts && p.ts > t0 && p.ts <= t1 + 500);
    const ticksMs = inWin.flatMap((p) => p.ticks.map((n: number) => n / 1e6));
    const gc = inWin.flatMap((p) => p.gc);
    const gcPauses = gc.filter((g: any) => !/concurrent cycle/i.test(g[1])).map((g: any) => g[2]);
    const cpuByGroup: Record<string, number> = {};
    for (const p of inWin) for (const [k, ns] of Object.entries<number>(p.cpuNs)) cpuByGroup[k] = (cpuByGroup[k] ?? 0) + ns;
    const winS = (t1 - t0) / 1000;
    // the server socket threads, whatever transport names them (Netty Epoll/IOUring/NIO Server IO #)
    const netIoPct = +(Object.entries(cpuByGroup).filter(([k]) => /^Netty .*IO/.test(k)).reduce((x, [, ns]) => x + ns, 0) / 1e7 / winS).toFixed(1);
    const threadPct = Object.fromEntries(Object.entries(cpuByGroup).filter(([, ns]) => ns / 1e7 / winS >= 0.5).sort((x, y) => y[1] - x[1]).map(([k, ns]) => [k, +(ns / 1e7 / winS).toFixed(1)]));
    let bots: any = null;
    if (existsSync(botsOut)) {
      const bl = readFileSync(botsOut, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l)).filter((b) => b.ts > t0 && b.ts <= t1 + 500);
      const sum = (k: string) => bl.reduce((x, b) => x + b[k], 0);
      bots = {
        online: Math.min(...bl.map((b) => b.online)),
        wireInKBs: +(sum("bytesIn") / 1024 / winS).toFixed(1), wireOutKBs: +(sum("bytesOut") / 1024 / winS).toFixed(1),
        packetsInPerS: Math.round(sum("packetsIn") / winS), packetsOutPerS: Math.round(sum("packetsOut") / winS),
        chunksPerS: +(sum("chunks") / winS).toFixed(1),
        chunkLatMs: summary(bl.flatMap((b) => b.chunkLatMs), 0),
        mainRttMs: summary(bl.flatMap((b) => b.rttMs), 1),
        swarmLoopLagMaxMs: Math.max(...bl.map((b) => b.loopLagMaxMs)),
        cpuPerBotPct: spawnedOk ? +((mean(windows.map((w) => w.botsCpuPct)) ?? 0) / spawnedOk).toFixed(2) : null,
      };
    }
    const tps = ticksMs.length / winS;
    // syscalls per second by thread group (read-like + write-like, /proc/<pid>/task/*/io); epoll_wait is not counted
    const syscalls: Record<string, { readPerS: number; writePerS: number; readKBs: number; writeKBs: number; userPct: number; kernelPct: number }> = {};
    const HZ = 100; // USER_HZ for /proc stat clock ticks
    for (const [k, v] of io1) {
      const u = io0.get(k);
      if (!u) continue;
      const r = (v.syscr - u.syscr) / winS, w = (v.syscw - u.syscw) / winS;
      const userPct = +(((v.utime - u.utime) / HZ / winS) * 100).toFixed(1), kernelPct = +(((v.stime - u.stime) / HZ / winS) * 100).toFixed(1);
      if (r + w >= 1 || userPct + kernelPct >= 1) syscalls[k] = { readPerS: Math.round(r), writePerS: Math.round(w), readKBs: +((v.rchar - u.rchar) / 1024 / winS).toFixed(1), writeKBs: +((v.wchar - u.wchar) / 1024 / winS).toFixed(1), userPct, kernelPct };
    }
    const m = machine();
    result.meta = {
      ...baseMeta, status: "ok", git: gitHead(), bootMs,
      bots: s.bots, botsJoined: spawnedOk, summonedEntities: (s.entitiesPerGroup + (s.farm ? s.farm.pens * s.farm.perPen : 0)) * s.groups.length, gamerules: s.gamerules ?? {}, warmupS: s.warmupS, measureS: winS,
      java: t.java, heapMb: t.heapMb, serverCpus: Number(a["server-cpus"]), botCpus: Number(a["bot-cpus"]), mods: prep.mods.length,
      host: { id: m.id, cpu: m.cpu, cores: m.cores, memGb: m.memGb, kernel: m.kernel, systemd: m.systemd, container: m.container }, job: m.job, log: run.logPath,
    };
    result.windows = windows;
    result.summary = {
      type: "summary",
      // mspt = time inside tickServer (what the game reports); wallMsPerTick and mainCpuMsPerTick also count work the main
      // thread does between ticks (packet handlers run as tasks there), which is what players feel when TPS drops.
      mspt: summary(ticksMs, 2), tps: +Math.min(20, tps).toFixed(2), ticks: ticksMs.length,
      wallMsPerTick: +((winS * 1000) / Math.max(1, ticksMs.length)).toFixed(2),
      mainCpuMsPerTick: +((cpuByGroup["Server thread"] ?? 0) / 1e6 / Math.max(1, ticksMs.length)).toFixed(2),
      ticksOver50ms: ticksMs.filter((x) => x > 50).length,
      heapUsedMb: summary(inWin.map((p) => p.heapUsedMb), 0),
      gc: { pauses: gcPauses.length, totalMs: gcPauses.reduce((x: number, y: number) => x + y, 0), maxMs: Math.max(0, ...gcPauses), pausePerMinMs: +((gcPauses.reduce((x: number, y: number) => x + y, 0) / winS) * 60).toFixed(0) },
      cpu: { serverPct: +(mean(windows.map((w) => w.serverCpuPct)) ?? 0).toFixed(1), botsPct: +(mean(windows.map((w) => w.botsCpuPct)) ?? 0).toFixed(1), netIoPct, threadsPct: threadPct },
      box: { load1: summary(loads, 2), otherCpuPct: +(mean(windows.map((w) => w.otherCpuPct)) ?? 0).toFixed(1) },
      serverRssMb: Math.max(...windows.map((w) => w.serverRssMb)),
      ...(work?.after ? { work: { steps: work.after.steps - work.before.steps, chunks: work.after.chunks - work.before.chunks, packets: work.after.packets - work.before.packets, waitingChunks: work.after.waiting,
        seconds: +winS.toFixed(2), serverCpuMs: Math.round((prev.srv - c0.srv) / 1000) } } : {}),
      entities: { start: entStart, end: entEnd }, players: Number(players ?? NaN),
      ...(plan ? { base: { end: baseEnd, actions: actionCosts(actionEvents, inWin, plan.spec.actions.windowS) } } : {}),
      bots,
      syscalls,
    };
    if (o.profile && existsSync(profFile)) {
      result.profile = { type: "profile", ...summariseProfile(profFile, prep.mappings, prep.tsrg, ticksMs.length, 1) };
      writeFileSync(join(dir, "profile.deobf.collapsed"), result.profile._deobf);
      delete result.profile._deobf;
    }
  } catch (e) {
    o.pair?.leave();
    // a failed or interrupted run still leaves its results file: the run line says why, with machine and job
    const m = machine();
    mkdirSync(RESULTS, { recursive: true });
    const failFile = join(RESULTS, `${id}.jsonl`);
    writeFileSync(failFile, noHome(JSON.stringify({ ...baseMeta, status: run.stopping ? "interrupted" : "failed", cause: causeOf(e), git: gitHead(), host: { id: m.id, cpu: m.cpu, cores: m.cores, memGb: m.memGb, kernel: m.kernel, systemd: m.systemd, container: m.container, load1: m.load1 }, job: m.job, log: run.logPath, serverLog: server?.logPath ?? null })) + "\n");
    log(`wrote ${failFile} (status ${run.stopping ? "interrupted" : "failed"})`);
    throw e;
  } finally {
    if (actions) await actions.stop().catch(() => {});
    if (swarm) await swarm.stop();
    if (a.strace && server) await detachStrace(server, join(dir, "strace.txt"), log);
    await server?.stop();
    // every outcome frees the disk (shared, ~90% full); console.log stays, it is what a failed row points at
    if (!a["keep-run"]) for (const d of ["world", "mods", "logs", "libraries"]) rmSync(join(dir, d), { recursive: true, force: true });
  }
  const straceFile = join(dir, "strace.txt");
  if (a.strace && existsSync(straceFile) && result.summary) {
    // strace -c table: "% time seconds usecs/call calls errors syscall"; whole run (setup included), so per-packet ratios
    // use the bots' whole-run packet totals
    const calls: Record<string, number> = {};
    for (const l of readFileSync(straceFile, "utf8").split("\n")) {
      const m = l.trim().match(/^[\d.]+\s+[\d.]+\s+\d+\s+(\d+)\s+(?:\d+\s+)?([a-z_0-9]+)$/);
      if (m && m[2] !== "total") calls[m[2]] = Number(m[1]);
    }
    const bl = existsSync(botsOut) ? readFileSync(botsOut, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l)) : [];
    const pin = bl.reduce((x, b) => x + b.packetsIn, 0), pout = bl.reduce((x, b) => x + b.packetsOut, 0);
    const sock = (re: RegExp) => Object.entries(calls).filter(([k]) => re.test(k)).reduce((x, [, v]) => x + v, 0);
    result.summary.strace = { calls, packetsToBots: pin, packetsFromBots: pout,
      sendSyscallsPerPacketOut: +(sock(/^(write|writev|sendto|sendmsg)$/) / Math.max(1, pin)).toFixed(3),
      recvSyscallsPerPacketIn: +(sock(/^(read|readv|recvfrom|recvmsg)$/) / Math.max(1, pout)).toFixed(3),
      epollWaitsPerS: +(sock(/^epoll_p?wait$/) / Math.max(1, (Date.now() - startedAt) / 1000)).toFixed(0) };
    result.meta.strace = true;
  }
  if (captureFrom) {
    // ranges: EntityType clientTrackingRange (chunks) of vanilla 1.20/1.21, x16, capped by view distance (ChunkMap.TrackedEntity)
    const st: any = readNbtFile(captureFrom);
    const c = st.data.contents.cap;
    const ticks = Array.from({ length: CAPTURE_TICKS }, (_, i) => Object.fromEntries(Object.entries<any>(c[`t${i}`] ?? {}).map(([k, v]) => [k, v.map((p: number[]) => [...p])])));
    const out = join(ROOT, ".runs", "capture", `${id}.json`);
    mkdirSync(join(ROOT, ".runs", "capture"), { recursive: true });
    writeFileSync(out, JSON.stringify({ run: id, target: t.id, viewDistance: VIEW, trackingRangeChunks: { player: 32, item: 6, experience_orb: 6, arrow: 4, villager: 10, cow: 10, sheep: 10, pig: 10, chicken: 10, horse: 10, donkey: 10, llama: 10, goat: 10, rabbit: 8, fox: 8, wolf: 10, parrot: 8, turtle: 10, frog: 10, axolotl: 10, dolphin: 5, squid: 5, glow_squid: 10, cod: 4, salmon: 4, tropical_fish: 4, bat: 5, default_monster: 8 }, ticks }));
    log(`captured ${CAPTURE_TICKS} ticks of positions -> ${out}`);
  }
  mkdirSync(RESULTS, { recursive: true });
  const outFile = join(RESULTS, `${id}.jsonl`);
  const lines = [result.meta, ...result.windows.map((w: any) => ({ type: "window", ...w })), result.summary, ...(result.profile ? [result.profile] : [])];
  writeFileSync(outFile, noHome(lines.map((l) => JSON.stringify(l)).join("\n")) + "\n");
  log(`wrote ${outFile}`);
  printRun(outFile);
  return outFile;
}

// ---------------- report ----------------
function load(file: string) {
  const lines = readFileSync(file, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l));
  return { file, meta: lines.find((l) => l.type === "run"), summary: lines.find((l) => l.type === "summary"), profile: lines.find((l) => l.type === "profile") };
}

function row(label: string, x: any, y?: any, lowerBetter = true) {
  const f = (v: any) => (v === null || v === undefined || Number.isNaN(v) ? "—" : typeof v === "number" ? String(v) : String(v));
  let d = "";
  if (y !== undefined && typeof x === "number" && typeof y === "number" && y !== 0) {
    const ch = ((x - y) / Math.abs(y)) * 100;
    d = `${ch >= 0 ? "+" : ""}${ch.toFixed(1)}%${Math.abs(ch) >= 2 ? (ch < 0 === lowerBetter ? " better" : " worse") : ""}`;
  }
  return `  ${label.padEnd(26)} ${f(x).padStart(10)}${y !== undefined ? `  ${f(y).padStart(10)}  ${d}` : ""}`;
}

function printRun(file: string, vsFile?: string) {
  const r = load(file);
  const p = vsFile ? load(vsFile) : undefined;
  const s = r.summary, q = p?.summary;
  console.log(`\n${r.meta.id}  (${r.meta.botsJoined}/${r.meta.bots} bots, ${r.meta.measureS.toFixed(0)}s, git ${r.meta.git})`);
  if (p) console.log(`  vs ${p.meta.id}\n  ${"".padEnd(26)} ${"this".padStart(10)}  ${"previous".padStart(10)}`);
  const lines = [
    ["main CPU ms/tick", s.mainCpuMsPerTick, q?.mainCpuMsPerTick], ["wall ms/tick", s.wallMsPerTick, q?.wallMsPerTick], ["MSPT avg", s.mspt.avg, q?.mspt.avg], ["MSPT p50", s.mspt.p50, q?.mspt.p50], ["MSPT p95", s.mspt.p95, q?.mspt.p95], ["MSPT p99", s.mspt.p99, q?.mspt.p99], ["MSPT max", s.mspt.max, q?.mspt.max],
    ["TPS", s.tps, q?.tps, false], ["ticks > 50 ms", s.ticksOver50ms, q?.ticksOver50ms],
    ["heap used p50 MB", s.heapUsedMb.p50, q?.heapUsedMb.p50], ["server RSS MB", s.serverRssMb, q?.serverRssMb],
    ["GC pauses /min ms", s.gc.pausePerMinMs, q?.gc.pausePerMinMs], ["GC max pause ms", s.gc.maxMs, q?.gc.maxMs],
    ["server CPU %", s.cpu.serverPct, q?.cpu.serverPct], ["  main thread %", s.cpu.threadsPct["Server thread"], q?.cpu.threadsPct["Server thread"]],
    ["  network I/O threads %", s.cpu.netIoPct, q?.cpu.netIoPct],
    ["    of which kernel %", netKernel(s), q && netKernel(q)],
    ["bots CPU %", s.cpu.botsPct, q?.cpu.botsPct],
    ["main RTT p50 ms", s.bots?.mainRttMs.p50, q?.bots?.mainRttMs.p50], ["main RTT p99 ms", s.bots?.mainRttMs.p99, q?.bots?.mainRttMs.p99],
    ["chunk latency p50 ms", s.bots?.chunkLatMs.p50, q?.bots?.chunkLatMs.p50], ["chunk latency p95 ms", s.bots?.chunkLatMs.p95, q?.bots?.chunkLatMs.p95],
    ["chunks/s", s.bots?.chunksPerS, q?.bots?.chunksPerS, false], ["wire to bots KB/s", s.bots?.wireInKBs, q?.bots?.wireInKBs],
    ["entities (end)", s.entities.end, q?.entities.end, false], ["box other CPU %", s.box.otherCpuPct, q?.box.otherCpuPct], ["box load1 avg", s.box.load1.avg, q?.box.load1.avg],
  ] as const;
  for (const [l, x, y, lb] of lines) console.log(row(l, x, p ? y : undefined, lb ?? true));
  const ba = s.base?.actions, qa = q?.base?.actions;
  if (ba) {
    console.log(`  lived-in base: ${JSON.stringify(r.meta.base ? Object.fromEntries(Object.entries(r.meta.base).filter(([k]) => k !== "actions")) : {})}; base entities at end ${s.base.end?.entities} (${s.base.end?.items} items)`);
    console.log(row("MSPT p50 outside actions", ba.quiet.p50, qa?.quiet.p50));
    console.log(row("MSPT max outside actions", ba.quiet.max, qa?.quiet.max));
    for (const [k, v] of Object.entries<any>(ba.byKind)) {
      console.log(row(`${k} worst tick p50 ms`, v.worstMs.p50, qa?.byKind[k]?.worstMs.p50));
      console.log(row(`${k} worst tick max ms`, v.worstMs.max, qa?.byKind[k]?.worstMs.max) + `  (n=${v.n}, window ${ba.windowS} s)`);
    }
  }
  if (r.profile) {
    console.log(`  profile (main thread CPU ms per tick):`);
    for (const st of r.profile.stages.slice(0, 14)) console.log(`    ${st.stage.padEnd(36)} ${String(st.msPerTick).padStart(7)} ms  ${String(st.pct).padStart(5)}%`);
  }
}

/** kernel CPU % of the Netty I/O threads (comm is cut to 15 chars: "Netty Epoll Ser", "Netty IOUring S") */
const netKernel = (s: any) => s.syscalls ? +Object.entries<any>(s.syscalls).filter(([k]) => /^Netty /.test(k)).reduce((x, [, v]) => x + (v.kernelPct ?? 0), 0).toFixed(1) : undefined;
function report() {
  // bench runs only (stamp-target-scenario…), not oracle proofs or netbench files
  const files = readdirSync(RESULTS).filter((f) => /^\d{8}-\d{6}-/.test(f) && f.endsWith(".jsonl") && !f.includes("-netbench-")).sort();
  const target = positionals[1] ? resolve(positionals[1]) : join(RESULTS, files.at(-1)!);
  let vs = a.vs;
  if (!vs) {
    const me = load(target);
    const prev = files.map((f) => join(RESULTS, f)).filter((f) => f !== target && f < target).map(load).filter((x) => x.meta?.target === me.meta.target && x.meta?.scenario === me.meta.scenario && !!x.meta?.profiled === !!me.meta.profiled).at(-1);
    vs = prev?.file;
  }
  printRun(target, vs);
}

/** Groups runs by (target, scenario, variant, group) and prints mean ± stdev for an A/B set. */
function abSummary(files: string[]) {
  const runs = files.map(load);
  const by = new Map<string, any[]>();
  for (const r of runs) { const k = r.meta.variant; by.set(k, [...(by.get(k) ?? []), r]); }
  const keys = [["MSPT avg", (s: any) => s.mspt.avg], ["MSPT p95", (s: any) => s.mspt.p95], ["MSPT p99", (s: any) => s.mspt.p99], ["server CPU %", (s: any) => s.cpu.serverPct], ["main RTT p99", (s: any) => s.bots?.mainRttMs.p99], ["chunk lat p95", (s: any) => s.bots?.chunkLatMs.p95], ["GC ms/min", (s: any) => s.gc.pausePerMinMs]] as const;
  console.log(`\nA/B (${runs.length} runs): mean ± stdev [min..max]`);
  for (const [label, f] of keys) {
    const parts = [...by.entries()].map(([v, rs]) => { const xs = rs.map((r) => f(r.summary)).filter((x) => typeof x === "number"); return `${v} ${mean(xs)?.toFixed(2)} ± ${stdev(xs).toFixed(2)} [${Math.min(...xs)}..${Math.max(...xs)}]`; });
    console.log(`  ${label.padEnd(14)} ${parts.join("   ")}`);
  }
  // lock-step scenarios: the whole server's cost of the same work, or no figure at all when the work differed
  for (let i = 0; i + 1 < runs.length; i += 2) {
    const [x, y] = [runs[i], runs[i + 1]].map((r) => r.summary?.work);
    if (!x || !y) continue;
    const off = (k: string) => Math.abs(x[k] - y[k]) / Math.max(1, x[k], y[k]), bad = Object.entries({ steps: 0, chunks: 0.02, packets: 0.05 }).filter(([k, most]) => off(k) > most).map(([k]) => k); // mobs wander at random, and what they do is most of the packets
    console.log(`\nsame work: ${bad.length ? `NO (${bad.map((k) => `${k} ${x[k]} and ${y[k]}`).join("; ")}): the totals below compare nothing` : `yes, ${x.steps} ticks; chunks ${x.chunks} and ${y.chunks}, packets ${x.packets} and ${y.packets}`}`);
    console.log(`  whole server CPU  ${x.serverCpuMs} -> ${y.serverCpuMs} ms (${(x.serverCpuMs / y.serverCpuMs).toFixed(2)}x)\n  time taken        ${x.seconds} -> ${y.seconds} s (${(x.seconds / y.seconds).toFixed(2)}x)`);
  }
}

/** Recomputes the profile line of a finished run from its kept capture (after a stage-rule or deobf change). */
async function reprofile(file: string) {
  const lines = readFileSync(file, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l));
  const meta = lines.find((l) => l.type === "run"), sum = lines.find((l) => l.type === "summary");
  const prep = await prepareServer(await resolveTarget(meta.targetSpec ?? meta.target));
  const cap = join(serverDirFor(meta.id), "profile.collapsed");
  const p: any = { type: "profile", ...summariseProfile(cap, prep.mappings, prep.tsrg, sum.ticks, 1) };
  writeFileSync(join(serverDirFor(meta.id), "profile.deobf.collapsed"), p._deobf);
  delete p._deobf;
  writeFileSync(file, [...lines.filter((l) => l.type !== "profile"), p].map((l) => JSON.stringify(l)).join("\n") + "\n");
  printRun(file);
}

// ---------------- main ----------------
const cmd = positionals[0] ?? "run";

/** What the command needs, without downloading (tools/lib/machine.ts preflight). */
function needsOf(): Needs {
  if (cmd === "report" || cmd === "ab-report") return {};
  const spec = a.target!;
  const known = TARGETS[spec];
  if (!known && !spec.startsWith("pack:")) throw new Error(`unknown target ${spec}; targets: ${Object.keys(TARGETS).join(", ")}, or pack:<name or dir>`);
  if (!SCENARIOS[a.scenario!]) throw new Error(`unknown scenario ${a.scenario}; scenarios: ${Object.keys(SCENARIOS).join(", ")}`);
  const n: Needs = { jdks: [17], diskGb: 2, memGb: 6, bins: a.profile ? ["tar"] : [] }; // 17 builds the probe agent
  if (known) { n.vanilla = [known.mc]; n.jdks!.push(javaForMc(known.mc)); n.memGb = Math.ceil((a.heap ? Number(a.heap) : known.heapMb) / 1024) + 2; }
  else {
    const p = parsePackArg(spec.slice(5));
    if (p.name) n.packs = [p.name];
    else n.files = [{ path: home(spec.slice(5)), what: "pack server folder", fix: "install it first, or use a pinned pack:<name> (tools/manifest.toml [packs])" }];
    n.diskGb = 4; n.memGb = 12;
  }
  return n;
}

await main(`bench-${cmd}`, needsOf, async (r) => {
  run = r;
  const sDef = SCENARIOS[a.scenario!];
  if (a.base && !sDef.base) throw new Error(`--base sizes a lived-in base; scenario ${sDef.id} has none (${Object.values(SCENARIOS).filter((x) => x.base).map((x) => x.id).join(", ")} do)`);
  const s0: Scenario = sDef.base ? { ...sDef, base: withOverrides(sDef.base, a.base) } : sDef;
  // `report` reads finished runs and needs no target; every other command resolves pack: specs too.
  const t0 = cmd === "report" ? TARGETS[a.target!] : await resolveTarget(a.target!, { java: a.java ? Number(a.java) : undefined });
  const t = a.heap && t0 ? { ...t0, heapMb: Number(a.heap) } : t0;
  // named test agents, built on demand: @netswap = Netty's server socket on io_uring (tools/netswap)
  const named = async (v?: string) => (v === "@netswap" ? await netswapAgent() : v);
  a.agent = await named(a.agent);
  a["a-agent"] = await named(a["a-agent"]);
  a["b-agent"] = await named(a["b-agent"]);
  if (cmd === "report") report();
  else if (cmd === "template") await ensureTemplate(t, s0, await prepareServer(t));
  else if (cmd === "run") {
    for (let i = 0; i < Number(a.repeat); i++) { run.check(); await runOnce({ t, s: s0, v: { name: a.agent || a["jvm-arg"]!.length ? "custom" : "stock", agent: a.agent, jvmArgs: a["jvm-arg"]! }, tag: a.tag!, profile: a.profile!, rep: i }); }
  } else if (cmd === "ab") {
    const group = `ab-${Date.now().toString(36)}`;
    const A: Variant = { name: a["a-name"]!, agent: a["a-agent"], jvmArgs: a["a-jvm-arg"]! };
    const B: Variant = { name: a["b-name"]!, agent: a["b-agent"], jvmArgs: a["b-jvm-arg"]! };
    const files: string[] = [];
    // Both sides at the same moment: on a shared machine two runs one after the other meet different loads, and that difference is larger than most changes.
    await ensureTemplate(t, s0, await prepareServer(t));
    await waitForQuietBox();
    for (let i = 0; i < Number(a.repeat); i++) { run.check(); const pair = new Pair(2); files.push(...await Promise.all([A, B].map((v) => runOnce({ pair, t, s: s0, v, tag: a.tag!, profile: a.profile!, group, rep: i, leased: true })))); }
    abSummary(files);
  } else if (cmd === "ab-report") abSummary(positionals.slice(1));
  else if (cmd === "reprofile") await reprofile(positionals[1]);
  else throw new Error(`unknown command ${cmd}`);
});
