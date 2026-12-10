// Agent smoke proof on real servers: `bun agent/smoke.ts --target forge-1.12.2|forge-1.20.1|fabric-1.21 [--modes stock,discover,patch] [--agent-args X]`.
// Each mode starts the server in a systemd --user scope (2 cores, 4 GB, port 26000-26299), joins a bot, stops it cleanly, and
// checks the log has no errors the stock run didn't have. Writes results/agent/<target>/<mode>[-<tag>].{manifest.json,log-errors.txt} and smoke.jsonl.
import { spawn, type ChildProcess } from "node:child_process";
import { connect } from "node:net";
import { createHash } from "node:crypto";
import { $ } from "bun";
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, symlinkSync, writeFileSync, appendFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { parseArgs } from "node:util";

const ROOT = join(import.meta.dir, "..");
const HOME = homedir();
const MMT = join(HOME, ".mmt");

interface Mod { file: string; url: string; sha1: string }
interface Target {
  java: number;
  /** heap in GB; the scope gets one more */
  heapGb?: number;
  /** server install to link from */
  install: string;
  link: string[];
  /** java args after the JVM options, relative to the instance dir */
  launch: string[];
  mods?: Mod[] | (() => Mod[]);
  bot: { kind: "legacy-340" } | { kind: "track3"; version: string; forge: boolean };
  /** a log line that means the server finished starting */
  done: RegExp;
}

/** Track 3's pinned Forge 1.20.1 mod set (31 jars), read from their lock file and their shared download cache. */
function track3Mods(): Mod[] {
  const lock = JSON.parse(readFileSync(join(BOT_ROOT(), "targets", "forge-1.20.1.mods.json"), "utf8"));
  return lock.files.map((f: any) => ({ file: f.file, url: f.url, sha1: f.sha1 }));
}

const FABRIC_MODS: Mod[] = [
  { file: "fabric-api-0.102.0+1.21.jar", url: "https://cdn.modrinth.com/data/P7dR8mSH/versions/oGwyXeEI/fabric-api-0.102.0%2B1.21.jar", sha1: "43035a1c6f506285a9910bc8038d1b1b925f8dd1" },
  { file: "lithium-fabric-0.15.2+mc1.21.1.jar", url: "https://cdn.modrinth.com/data/gvQqBUqZ/versions/Yu6L8EnD/lithium-fabric-0.15.2%2Bmc1.21.1.jar", sha1: "72d9c51e9ece62018f290bfbbf7bbb87190cc7ed" },
  { file: "ferritecore-7.0.0-fabric.jar", url: "https://cdn.modrinth.com/data/uXXizFIs/versions/wmIZ4wP4/ferritecore-7.0.0-fabric.jar", sha1: "95b18b0f1673bbbe328812c3052cc1a921591f0f" },
];

const TARGETS: Record<string, Target> = {
  "forge-1.12.2": {
    java: 8,
    install: join(MMT, "packs/loaders/forge-1.12.2-14.23.5.2864"),
    link: ["libraries", "minecraft_server.1.12.2.jar", "forge-1.12.2-14.23.5.2864.jar"],
    launch: ["-jar", "forge-1.12.2-14.23.5.2864.jar", "nogui"],
    bot: { kind: "legacy-340" },
    done: /Done \([\d.]+s\)!/,
  },
  "forge-1.20.1": {
    java: 17,
    install: join(MMT, "mc-hyper/forge/1.20.1-47.4.28"),
    link: ["libraries"],
    launch: ["@libraries/net/minecraftforge/forge/1.20.1-47.4.28/unix_args.txt", "nogui"],
    mods: track3Mods,
    heapGb: 6,
    bot: { kind: "track3", version: "1.20.1", forge: true },
    done: /Done \([\d.]+s\)!/,
  },
  "fabric-1.21": fabric121(FABRIC_MODS),
  // Krypton swaps in its own native packet codecs, so vanilla's are never loaded: the agent must find nothing to patch and stay out.
  "fabric-1.21-krypton": fabric121([...FABRIC_MODS, { file: "krypton-0.2.8.jar", url: "https://cdn.modrinth.com/data/fQEb0iXm/versions/Acz3ttTp/krypton-0.2.8.jar", sha1: "73e792eb5f120787becda4b87b6ff18b26caea50" }]),
};

function fabric121(mods: Mod[]): Target {
  return {
    java: 21,
    install: join(MMT, "packs/loaders/fabric-1.21-0.20.1"),
    link: ["libraries", "server.jar", "fabric-server-launch.jar"],
    launch: ["-jar", "fabric-server-launch.jar", "nogui"],
    mods,
    bot: { kind: "track3", version: "1.21.1", forge: false },
    done: /Done \([\d.]+s\)!/,
  };
}

const { values: a } = parseArgs({
  options: {
    target: { type: "string" },
    modes: { type: "string", default: "stock,discover,patch" },
    "agent-args": { type: "string", default: "" },
    tag: { type: "string", default: "" },
    bot: { type: "string" },
    "silence-s": { type: "string", default: "240" },
    "play-s": { type: "string", default: "25" },
  },
});
const BOT_ROOT = () => a.bot ?? process.env.MCHYPER_BOT ?? join(ROOT, "tools");
const target = TARGETS[a.target ?? ""];
if (!target) throw new Error(`--target one of ${Object.keys(TARGETS).join(", ")}`);
const tid = a.target!;
const jar = join(ROOT, "build", "mc-hyper.jar");
const lib = join(ROOT, "target", "release", "libmchyper.so");
if (!existsSync(jar)) throw new Error("build the agent first: bun agent/build.ts");
const java = join(MMT, "jdks", `temurin-${target.java}-linux-x64`, "bin", "java");
const out = join(ROOT, "results", "agent", tid);
mkdirSync(out, { recursive: true });

// ---- cleanup: every scope we start is stopped, also on error and Ctrl-C ----
const live = new Set<string>();
async function stopUnit(unit: string) {
  await $`systemctl --user stop ${unit}.scope`.quiet().nothrow();
  live.delete(unit);
}
async function cleanup() { for (const u of [...live]) await stopUnit(u); }
process.on("SIGINT", async () => { await cleanup(); process.exit(130); });
process.on("SIGTERM", async () => { await cleanup(); process.exit(143); });

async function freePort(): Promise<number> {
  for (let p = 26000; p < 26300; p++) {
    const busy = await new Promise<boolean>((res) => {
      const s = connect({ host: "127.0.0.1", port: p });
      s.once("connect", () => { s.destroy(); res(true); });
      s.once("error", () => res(false));
    });
    if (!busy) return p;
  }
  throw new Error("no free port in 26000-26299");
}

async function modFile(m: Mod): Promise<string> {
  const dir = join(MMT, "mc-hyper", "mods");
  const f = join(dir, m.sha1);
  if (!existsSync(f)) {
    mkdirSync(dir, { recursive: true });
    const r = await fetch(m.url);
    if (!r.ok) throw new Error(`${m.url}: ${r.status}`);
    const b = new Uint8Array(await r.arrayBuffer());
    const sum = createHash("sha1").update(b).digest("hex");
    if (sum !== m.sha1) throw new Error(`${m.file}: sha1 ${sum} != ${m.sha1}`);
    await Bun.write(f, b);
  }
  return f;
}

async function prepare(dir: string, port: number) {
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  for (const l of target.link) symlinkSync(join(target.install, l), join(dir, l));
  const mods = typeof target.mods === "function" ? target.mods() : target.mods ?? [];
  if (mods.length) {
    mkdirSync(join(dir, "mods"));
    for (const m of mods) symlinkSync(await modFile(m), join(dir, "mods", m.file));
  }
  writeFileSync(join(dir, "eula.txt"), "eula=true\n");
  writeFileSync(join(dir, "server.properties"), [
    `server-port=${port}`, "server-ip=127.0.0.1", "online-mode=false", "level-seed=mchyper", "view-distance=6", "simulation-distance=6",
    // threshold 0: every packet both ways is compressed, so the encoder and decoder see thousands of calls in a short run
    "network-compression-threshold=0", "spawn-protection=0", "enable-rcon=false", "enable-query=false", "max-players=4", "sync-chunk-writes=false",
  ].join("\n") + "\n");
}

interface RunResult { mode: string; ok: boolean; started: boolean; joined: boolean; stoppedCleanly: boolean; chunks: number; packetsOut: number; doneS?: number; errors: string[]; error?: string; manifest?: any }

/** Error-level lines and exception headers in a log, normalised so runs can be diffed (times, ids, addresses stripped). */
function logErrors(log: string): string[] {
  const out = new Set<string>();
  for (const line of log.split("\n")) {
    if (!/\b(ERROR|FATAL|SEVERE)\b|^\S*(Exception|Error)\b|^WARNING: .*restricted|Caused by:/.test(line)) continue;
    out.add(line.replace(/^\[[^\]]*\]\s*/, "").replace(/\[\d\d:\d\d:\d\d[^\]]*\]/g, "").replace(/\d{2}:\d{2}:\d{2}/g, "").replace(/@[0-9a-f]{4,}/g, "@*").replace(/\b\d{3,}\b/g, "#").trim());
  }
  return [...out].sort();
}

async function runMode(mode: string): Promise<RunResult> {
  const port = await freePort();
  const dir = join(ROOT, ".runs", "smoke", `${tid}-${mode}`);
  await prepare(dir, port);
  const unit = `mchyper-agent-smoke-${tid.replace(/\./g, "_")}-${mode}-${process.pid}`;
  const agentArg = mode === "stock" ? [] : [`-javaagent:${jar}=mode=${mode === "discover" ? "discover" : "patch"},out=${join(dir, "mc-hyper")}${mode === "patch" && existsSync(lib) ? `,native=${lib}` : ""}${a["agent-args"] ? "," + a["agent-args"] : ""}`];
  const argv = ["systemd-run", "--user", "--scope", "--quiet", `--unit=${unit}`, "-p", "CPUQuota=200%", "-p", `MemoryMax=${(target.heapGb ?? 3) + 1}G`,
    java, "-Xms1G", `-Xmx${target.heapGb ?? 3}G`, "-Djava.awt.headless=true", ...agentArg, ...target.launch];
  const res: RunResult = { mode, ok: false, started: false, joined: false, stoppedCleanly: false, chunks: 0, packetsOut: 0, errors: [] };
  const t0 = Date.now();
  live.add(unit);
  const proc: ChildProcess = spawn(argv[0], argv.slice(1), { cwd: dir, stdio: ["pipe", "pipe", "pipe"] });
  let log = "";
  let lastOutput = Date.now();
  const waiters: { re: RegExp; resolve: () => void }[] = [];
  const onData = (d: Buffer) => {
    const s = d.toString();
    log += s;
    lastOutput = Date.now();
    for (const w of [...waiters]) if (w.re.test(log)) { waiters.splice(waiters.indexOf(w), 1); w.resolve(); }
  };
  proc.stdout!.on("data", onData);
  proc.stderr!.on("data", onData);
  const exited = new Promise<number | null>((r) => proc.on("exit", (c) => r(c)));
  let hasExited = false;
  exited.then(() => { hasExited = true; });
  /** Resolves when the log matches; rejects if the process exits or the log goes silent (liveness, not a wall clock). */
  const waitLog = (re: RegExp, what: string) => new Promise<void>((resolve, reject) => {
    if (re.test(log)) return resolve();
    waiters.push({ re, resolve });
    const tick = setInterval(() => {
      if (hasExited) { clearInterval(tick); reject(new Error(`server exited before ${what}`)); }
      else if (Date.now() - lastOutput > Number(a["silence-s"]) * 1000) { clearInterval(tick); reject(new Error(`log silent for ${a["silence-s"]} s before ${what}`)); }
    }, 1000);
    const done = resolve;
    waiters[waiters.length - 1].resolve = () => { clearInterval(tick); done(); };
  });
  try {
    await waitLog(target.done, "start-up finished");
    res.started = true;
    res.doneS = (Date.now() - t0) / 1000;
    const bot = await joinBot(port);
    res.joined = bot.joined;
    res.chunks = bot.chunks;
    res.packetsOut = bot.packetsOut;
    if (!bot.joined) throw new Error(`bot did not join: ${bot.reason}`);
    proc.stdin!.write("stop\n");
    const code = await Promise.race([exited, new Promise<"silent">((r) => {
      const t = setInterval(() => { if (hasExited) clearInterval(t); else if (Date.now() - lastOutput > 120_000) { clearInterval(t); r("silent"); } }, 1000);
    })]);
    res.stoppedCleanly = code === 0;
    if (code === "silent") throw new Error("server did not exit after stop");
  } catch (e: any) {
    res.error = e.message;
  } finally {
    await stopUnit(unit);
  }
  for (const f of ["logs/latest.log"]) if (existsSync(join(dir, f))) log += "\n" + readFileSync(join(dir, f), "utf8");
  writeFileSync(join(dir, "console.log"), log);
  res.errors = logErrors(log);
  writeFileSync(join(out, `${mode}${a.tag ? "-" + a.tag : ""}.log-errors.txt`), res.errors.join("\n") + "\n");
  const mf = join(dir, "mc-hyper", "manifest.json");
  if (existsSync(mf)) {
    res.manifest = JSON.parse(readFileSync(mf, "utf8"));
    cpSync(mf, join(out, `${mode}${a.tag ? "-" + a.tag : ""}.manifest.json`));
  }
  res.ok = res.started && res.joined && res.stoppedCleanly && !res.error;
  return res;
}

interface BotResult { joined: boolean; chunks: number; packetsOut: number; reason: string }

async function joinBot(port: number): Promise<BotResult> {
  const playMs = Number(a["play-s"]) * 1000;
  if (target.bot.kind === "legacy-340") return legacyBot(port, playMs);
  const { Bot } = await import(join(BOT_ROOT(), "bot", "bot.ts"));
  const { Writer } = await import(join(BOT_ROOT(), "bot", "proto.ts"));
  const bot = new Bot({ host: "127.0.0.1", port, name: "hyperSmoke", version: target.bot.version, forge: target.bot.forge, viewDistance: 6, chunksPerTick: 25, log: (m: string) => console.log(`  bot: ${m}`) });
  return new Promise<BotResult>((resolve) => {
    let spawned = false;
    const finish = (reason: string) => {
      const s = bot.snapshot();
      bot.close("smoke done");
      resolve({ joined: spawned, chunks: s.chunks, packetsOut: s.packetsOut, reason });
    };
    bot.onClose = (r: string) => { if (!spawned) resolve({ joined: false, chunks: 0, packetsOut: 0, reason: r }); };
    bot.onSpawn = () => {
      spawned = true;
      // a 2 KiB plugin message: the server's decoder must inflate it (threshold 0 compresses every client packet)
      bot.send("custom_payload", new Writer().str("mchyper:smoke").push(Buffer.alloc(2048, 7)));
      let step = 0;
      const walk = setInterval(() => { if (bot.closed) return clearInterval(walk); step++; bot.moveTo(bot.x + 0.2, bot.y, bot.z, 0); }, 100);
      setTimeout(() => { clearInterval(walk); finish(`played ${step} steps`); }, playMs);
    };
    bot.start().catch((e: any) => resolve({ joined: false, chunks: 0, packetsOut: 0, reason: e.message }));
  });
}

/** Minimal 1.12.2 (protocol 340) client on Track 3's framing: login, compression, keepalive, teleport confirm, chunks, one big plugin message. */
async function legacyBot(port: number, playMs: number): Promise<BotResult> {
  const { Framer, Writer } = await import(join(BOT_ROOT(), "bot", "proto.ts"));
  return new Promise<BotResult>((resolve) => {
    const sock = connect({ host: "127.0.0.1", port, noDelay: true });
    let state: "login" | "play" = "login";
    let joined = false, chunks = 0, packetsOut = 0, settled = false;
    const send = (id: number, w: any) => { packetsOut++; sock.write(framer.frame(id, w.done())); };
    const end = (reason: string) => { if (settled) return; settled = true; sock.destroy(); resolve({ joined, chunks, packetsOut, reason }); };
    const framer = new Framer((id: number, r: any) => {
      if (state === "login") {
        if (id === 0x03) framer.threshold = r.varInt();
        else if (id === 0x02) state = "play";
        else if (id === 0x00) end(`login disconnect: ${r.str()}`);
        return;
      }
      if (id === 0x1f) send(0x0b, new Writer().i64(r.i64()));
      else if (id === 0x20) chunks++;
      else if (id === 0x1a) end(`disconnect: ${r.str()}`);
      else if (id === 0x2f) {
        const x = r.f64(), y = r.f64(), z = r.f64(), yaw = r.f32(), pitch = r.f32();
        r.u8();
        send(0x00, new Writer().varInt(r.varInt()));
        send(0x0e, new Writer().f64(x).f64(y).f64(z).f32(yaw).f32(pitch).bool(true));
        if (!joined) {
          joined = true;
          send(0x04, new Writer().str("en_us").u8(6).varInt(0).bool(true).u8(0x7f).varInt(1));
          send(0x09, new Writer().str("MC|Brand").str("vanilla"));
          send(0x09, new Writer().str("mchyper:smoke").push(Buffer.alloc(2048, 7)));
          setTimeout(() => end("played"), playMs);
        }
      }
    });
    sock.on("connect", () => {
      send(0x00, new Writer().varInt(340).str("127.0.0.1").u16(port).varInt(2)); // vanilla client: no FML marker
      send(0x00, new Writer().str("hyperSmoke"));
    });
    sock.on("data", (d: Buffer) => { try { framer.feed(d); } catch (e: any) { end(`decode: ${e.message}`); } });
    sock.on("error", (e) => end(`socket: ${e.message}`));
    sock.on("close", () => end("closed"));
  });
}

// ---- main ----
const modes = a.modes!.split(",");
const results: RunResult[] = [];
try {
  for (const m of modes) {
    console.log(`${tid} ${m}: starting`);
    const r = await runMode(m);
    results.push(r);
    console.log(`${tid} ${m}: ${r.ok ? "ok" : "FAILED"} start ${r.doneS?.toFixed(1) ?? "-"} s, joined ${r.joined}, chunks ${r.chunks}, clean stop ${r.stoppedCleanly}, ${r.errors.length} error lines${r.error ? ", " + r.error : ""}`);
  }
} finally {
  await cleanup();
}
const stock = results.find((r) => r.mode === "stock");
const line: any = { type: "agent-smoke", date: new Date().toISOString(), target: tid, tag: a.tag, agentArgs: a["agent-args"], runs: [] };
let failed = false;
for (const r of results) {
  const newErrors = stock && r !== stock ? r.errors.filter((e) => !stock.errors.includes(e)) : [];
  const subsystems = r.manifest?.subsystems?.map((s: any) => ({ id: s.id, status: s.status, found: s.found?.map((f: any) => f.class) })) ?? null;
  if (!r.ok || newErrors.length) failed = true;
  if (newErrors.length) console.log(`${tid} ${r.mode}: NEW errors vs stock:\n  ${newErrors.join("\n  ")}`);
  line.runs.push({ mode: r.mode, ok: r.ok, startS: r.doneS, joined: r.joined, chunks: r.chunks, packetsOut: r.packetsOut, cleanStop: r.stoppedCleanly, error: r.error, newErrors, subsystems, patches: r.manifest?.patches, shadow: r.manifest?.shadow, backend: r.manifest?.compressionBackend });
}
appendFileSync(join(out, "smoke.jsonl"), JSON.stringify(line) + "\n");
console.log(`wrote ${join("results", "agent", tid)}`);
if (failed) process.exit(1);
