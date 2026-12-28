// The drop-in's exit check: recorded player sessions on a real 66-mod NeoForge server, replayed on plain Java and with the drop-in.
//   bun agent/session.ts score [<session>] [--json] [--fresh]   replays each recorded session with the drop-in and compares the outcome (pass or fail); in the first,
//                                         plain Java runs beside it for the speed (the real ratio). A result is kept by the hash of everything it depends on;
//                                         what does not fit in five minutes is left for the next call, --fresh measures again
//   bun agent/session.ts control <session>   plain Java alone against the recording (`dropin`: the drop-in alone)
//   bun agent/session.ts record <session>    plays the scripted players once on plain Java and writes agent/session/recording/<session>
// What the server receives is byte for byte the recording; what it sends and saves is hashed and compared. See agent/session/README.md.
import { $ } from "bun";
import { createHash } from "node:crypto";
import { closeSync, cpSync, existsSync, mkdirSync, openSync, readdirSync, readFileSync, renameSync, rmSync, statSync, symlinkSync, writeFileSync, writeSync } from "node:fs";
import { createServer, connect, type Socket } from "node:net";
import { cpus, homedir, loadavg } from "node:os";
import { basename, join, relative, resolve } from "node:path";
import { gunzipSync, gzipSync, inflateSync } from "node:zlib";
import { Bot, discoverServerNeoforgeChannels } from "../tools/bot/bot.ts";
import { harvestModsDir } from "../tools/bot/harvest.ts";
import { deserializeNfChannels, serializeNfChannels } from "../tools/bot/neoforge.ts";
import packetTable from "../tools/bot/packets.json";
import { offlineUuid, Reader } from "../tools/bot/proto.ts";
import { jdk } from "../tools/lib/fetch.ts";
import { SESSIONS, type PackName, type Session, type Work } from "./session/script.ts";

const ROOT = resolve(import.meta.dir, ".."), HERE = join(import.meta.dir, "session"), recording = (name: string) => join(HERE, "recording", name);
const CACHE = join(homedir(), ".cache", "mc-hyper", "dropin-session"), BUILD = join(ROOT, "build", "session");
const RUNS = join(CACHE, "runs", createHash("sha256").update(ROOT).digest("hex").slice(0, 12)); // a run wipes its folder first: two checkouts scoring at once (a builder and HQ) must not share one
const VERSION = "1.21.1", playerName = (i: number) => `SessionPlayer${i ? i + 1 : ""}`;
const sha = (b: string | Uint8Array) => createHash("sha256").update(b).digest("hex").slice(0, 16);
const say = (m: string) => console.error(m);

type Input = [tick: number, frames: string[], player?: number][];
type Family = { id: string; calls: number; ms: number };
interface Result {
  packets: Record<string, { n: number; hash: string }>; // by packet type, in the order the client received them
  ticks: string[]; // everything received, tick by tick: where two runs part
  saved: Record<string, { n: number; hash: string }>; // by kind of saved data
  savedEach: Record<string, string>;
  families: Family[];
  blood: Record<string, number>; // entries into the Blood library, counted by the harness's own wrappers around its native methods
  session: { ticks: number; serverMs: number; networkMs: number; wallMs: number; processMs: number; bytes: number;
    startMs: number; lifeMs: number; // CPU before the player joins, and from launch to exit
    threads: Record<string, number>; startThreads: Record<string, number> }; // CPU ms during the session by what the thread is for; adds up to processMs
  tickMs: number[];
}

// ---- the server ---------------------------------------------------------------------------------------------------------------------------
interface Pack { neoforge: string; mods: Record<string, string> }
/** The mods of a session's server: the first five sessions' 66, or the larger set of the same ATM10 8.7. */
const pack = (which: PackName = "small"): Pack => { const all = JSON.parse(readFileSync(join(HERE, "pack.json"), "utf8")); return { neoforge: all.neoforge, mods: which === "small" ? all.mods : all.large }; };
const channelsOf = (which: PackName = "small"): { channels: any; adhoc: string[] } => { const all = JSON.parse(readFileSync(join(HERE, "channels.json"), "utf8")); return which === "small" ? all : all.large; };

/** The pack's own files, found on this machine and checked by hash (once per file version). */
function modFolder(which?: PackName): string {
  const dir = process.env.MCHYPER_SESSION_MODS ?? join(homedir(), ".mmt", "packs", "atm10-8.7", "server", "mods");
  const seenFile = join(CACHE, "mods-checked.json"), seen: Record<string, string> = existsSync(seenFile) ? JSON.parse(readFileSync(seenFile, "utf8")) : {};
  const bad: string[] = [];
  for (const [name, want] of Object.entries(pack(which).mods)) {
    const file = join(dir, name);
    if (!existsSync(file)) { bad.push(`${name}: missing`); continue; }
    const s = statSync(file), stamp = `${file}:${s.size}:${s.mtimeMs}`;
    const got = seen[stamp] ??= createHash("sha256").update(readFileSync(file)).digest("hex");
    if (got !== want) bad.push(`${name}: not the recorded version`);
  }
  mkdirSync(CACHE, { recursive: true });
  writeFileSync(seenFile, JSON.stringify(seen));
  if (bad.length) throw new Error(`the session needs the ATM10 8.7 server's mods in ${dir} (or MCHYPER_SESSION_MODS):\n  ${bad.slice(0, 8).join("\n  ")}`);
  return dir;
}

function serverFolder(side: string, players: number, which?: PackName): string {
  const dir = join(RUNS, side), mods = modFolder(which), libraries = join(mods, "..", "libraries");
  if (!existsSync(join(libraries, "net/neoforged/neoforge", pack().neoforge))) throw new Error(`no NeoForge ${pack().neoforge} in ${libraries}`);
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(join(dir, "mods"), { recursive: true });
  symlinkSync(resolve(libraries), join(dir, "libraries"));
  for (const name of Object.keys(pack(which).mods)) symlinkSync(resolve(mods, name), join(dir, "mods", name));
  const id = (name: string) => offlineUuid(name).toString("hex").replace(/(.{8})(.{4})(.{4})(.{4})(.{12})/, "$1-$2-$3-$4-$5");
  mkdirSync(join(dir, "config"));
  writeFileSync(join(dir, "config", "fml.toml"), "maxThreads = 1\n"); // mods load one after the other: their registration order is part of the outcome
  writeFileSync(join(dir, "eula.txt"), "eula=true\n");
  writeFileSync(join(dir, "ops.json"), JSON.stringify(Array.from({ length: players }, (_, i) => ({ uuid: id(playerName(i)), name: playerName(i), level: 4, bypassesPlayerLimit: false }))));
  return dir;
}

const PROPERTIES = (port: number, own: Session["properties"] = {}) => Object.entries({
  "server-port": port, "server-ip": "127.0.0.1", "online-mode": false, "level-seed": 12345, "view-distance": 4, "simulation-distance": 4, gamemode: "creative", difficulty: "normal",
  "allow-flight": true, "spawn-protection": 0, "network-compression-threshold": 256, "max-tick-time": -1, "region-file-compression": "deflate", "enforce-secure-profile": false, "sync-chunk-writes": false, ...own,
}).map(([k, v]) => `${k}=${v}\n`).join("");

/** The deterministic core (inside java.base) and its agent, for the JDK that runs both sides. */
async function harness(): Promise<{ base: string; agent: string; java: string }> {
  const java = jdk(21), bin = join(java, ".."), libs = join(modFolder(), "..", "libraries", "org/ow2/asm");
  const asm = ["asm", "asm-tree", "asm-commons", "asm-analysis"].map((a) => { const v = readdirSync(join(libs, a)).sort((x, y) => x.localeCompare(y, "en", { numeric: true })).at(-1)!; return join(libs, a, v, `${a}-${v}.jar`); }).join(":");
  const src = ["java/PatchBase.java", "java/SessionAgent.java", "java/Relocate.java", "base/java/util/SessionCore.java", "base/java/util/SessionHash.java"].map((f) => join(HERE, f));
  const dir = join(BUILD, sha(src.map((f) => readFileSync(f, "utf8")).join("\0") + java + asm)), base = join(dir, "base"), agent = join(dir, "agent.jar");
  if (!existsSync(agent)) {
    rmSync(dir, { recursive: true, force: true });
    mkdirSync(join(dir, "classes"), { recursive: true });
    await $`${join(bin, "javac")} -nowarn --patch-module java.base=${join(HERE, "base")} -d ${base} ${src.slice(3)}`.quiet();
    await $`${join(bin, "javac")} -nowarn --patch-module java.base=${base} -cp ${asm} -d ${join(dir, "classes")} ${src.slice(0, 3)}`.quiet();
    await $`${java} -cp ${join(dir, "classes")}:${asm} PatchBase ${base}`.quiet();
    writeFileSync(join(dir, "mf"), "Manifest-Version: 1.0\nPremain-Class: SessionAgent\nCan-Retransform-Classes: true\nCan-Set-Native-Method-Prefix: true\n");
    await $`${java} -cp ${join(dir, "classes")}:${asm} Relocate ${agent} ${join(dir, "mf")} ${join(dir, "classes")} ${asm.split(":")}`.quiet();
  }
  return { base, agent, java };
}

const freePort = () => new Promise<number>((done) => { const s = createServer().listen(0, "127.0.0.1", () => { const p = (s.address() as any).port; s.close(() => done(p)); }); });

const JOBS: [RegExp, string][] = [[/^C1 /, "compiling (C1)"], [/^C2 /, "compiling (C2)"], [/^(G1|GC )/, "garbage collection"], [/^Server thread/, "server thread"], [/netty/i, "network threads"], [/hyper/i, "drop-in's own threads"]];
/** CPU ms so far of every thread of a process, HotSpot's own included, from Linux. Asked every tick into the same map: HotSpot ends idle compiler threads, and a dead thread's time is gone from /proc. */
function threadCpu(pid: number, out = new Map<string, [job: string, ms: number]>()): Map<string, [job: string, ms: number]> {
  let ids: string[] = [];
  try { ids = readdirSync(`/proc/${pid}/task`); } catch { return out; }
  for (const id of ids) try {
    const name = readFileSync(`/proc/${pid}/task/${id}/comm`, "utf8").trim();
    out.set(id, [JOBS.find(([re]) => re.test(name))?.[1] ?? "other threads", +readFileSync(`/proc/${pid}/task/${id}/schedstat`, "utf8").split(" ")[0] / 1e6]);
  } catch { /* the thread just ended */ }
  return out;
}

// ---- one replay ---------------------------------------------------------------------------------------------------------------------------
/** Whole frames (length prefix included) out of a byte stream. */
class Frames {
  private pending = Buffer.alloc(0);
  bytes = 0;
  readonly all: Buffer[] = [];
  feed(d: Buffer) {
    this.bytes += d.length;
    let buf = this.pending.length ? Buffer.concat([this.pending, d]) : d;
    for (;;) {
      let len = 0, p = 0, done = false;
      while (p < buf.length && !done) { len |= (buf[p] & 0x7f) << (7 * p); done = !(buf[p++] & 0x80); }
      if (!done || buf.length < p + len) break;
      this.all.push(Buffer.from(buf.subarray(0, p + len)));
      buf = buf.subarray(p + len);
    }
    this.pending = Buffer.from(buf);
  }
}

class Digest {
  private state = "login";
  private threshold = -1;
  private types = new Map<string, { n: number; h: ReturnType<typeof createHash> }>();
  private names: Record<string, Record<number, string>> = {};
  private tick = createHash("sha256");
  ticks: string[] = [];
  /** `whose`: which player heard it, where there are several. */
  constructor(private log?: { text: number; bodies: number; at: number }, private whose = "") {
    for (const [s, dirs] of Object.entries<any>((packetTable as any)[VERSION].states)) this.names[s] = Object.fromEntries(Object.entries(dirs.toClient ?? {}).map(([n, id]) => [id as number, n]));
  }
  packet(tick: number, frame: Buffer) {
    const r = new Reader(frame);
    r.varInt();
    let body = frame.subarray(r.off);
    if (this.threshold >= 0) { const n = r.varInt(); body = n ? inflateSync(frame.subarray(r.off)) : frame.subarray(r.off); if (n && body.length !== n) throw new Error("a packet inflates to the wrong length"); }
    const p = new Reader(body);
    const name = this.names[this.state]?.[p.varInt()] ?? "unknown";
    let id = `${this.whose}${this.state}.${name}`;
    if (name === "custom_payload") id += `.${p.str()}`;
    if (name === "compress") this.threshold = p.varInt();
    if (name === "success") this.state = "configuration";
    if (this.state === "configuration" && name === "finish_configuration") this.state = "play";
    if (name === "start_configuration") this.state = "configuration";
    const h = sha(body);
    let t = this.types.get(id);
    if (!t) this.types.set(id, (t = { n: 0, h: createHash("sha256") }));
    t.n++;
    t.h.update(h);
    this.tick.update(h);
    if (this.log) { writeSync(this.log.text, `${tick} ${id} ${body.length} ${h} ${this.log.at}\n`); writeSync(this.log.bodies, body); this.log.at += body.length; }
  }
  endTick() { this.ticks.push(this.tick.digest("hex").slice(0, 8)); this.tick = createHash("sha256"); }
  packets() { return Object.fromEntries([...this.types].sort(([a], [b]) => (a < b ? -1 : 1)).map(([k, t]) => [k, { n: t.n, hash: t.h.copy().digest("hex").slice(0, 16) }])); }
}

/** Boots the server, steps it tick by tick against the recorded input (or the scripted player), stops it and reads what it saved. */
async function run(side: string, name: string, dropin: string | undefined, input: Input | undefined): Promise<Result & { input: Input }> {
  const s = SESSIONS[name], h = await harness(), dir = serverFolder(`${side}-${name}`, s.players, s.pack), port = await freePort();
  writeFileSync(join(dir, "server.properties"), PROPERTIES(port, s.properties));
  const log = { text: openSync(join(dir, "packets.log"), "w"), bodies: openSync(join(dir, "packets.bin"), "w"), at: 0 };
  const blood: Record<string, number> = {}, families: Family[] = [], tickMs: number[] = [], recorded: Input = [];
  const given = Map.groupBy(input ?? [], ([tick]) => tick), last = input?.at(-1)?.[0]; // the last entry is the empty tick on which the players leave
  let before: Map<string, [string, number]> | undefined, startMs = 0, polling: Timer | undefined;
  const seenCpu = new Map<string, [string, number]>(), byJob = (m: Map<string, [string, number]>) => { const out: Record<string, number> = {}; for (const [, [job, ms]] of m) out[job] = (out[job] ?? 0) + ms; return out; };
  let session: Result["session"] | undefined, sent = 0, seen = 0, leftAt: number | undefined, wake: (() => void) | undefined, closed = "";

  /** A player's connection, and while recording the scripted player behind it, who answers what the server says and adds their own moves. */
  const players = Array.from({ length: s.players }, (_, i) => {
    const p = { game: undefined as Socket | undefined, frames: new Frames(), digest: new Digest(log, s.players > 1 ? `${i} ` : ""), out: [] as Buffer[], heard: {} as Record<string, () => void>, bot: undefined as Bot | undefined };
    const fake = { on(e: string, f: () => void) { p.heard[e] = f; return fake; }, write(b: Buffer) { p.out.push(Buffer.from(b)); }, destroy() {} } as unknown as Socket;
    p.bot = input ? undefined : new Bot({
      host: "127.0.0.1", port: 25565, name: playerName(i), version: VERSION, viewDistance: +(s.properties?.["view-distance"] ?? 4), chunksPerTick: 25, connect: () => fake,
      neoforge: deserializeNfChannels(channelsOf(s.pack).channels), adhocChannels: channelsOf(s.pack).adhoc,
    });
    if (p.bot) p.bot.onClose = (why) => { closed ||= `${playerName(i)}: ${why}`; };
    return p;
  });
  const START = 20, APART = 10; // one player logs in after the other
  const waiting = () => players.reduce((n, p) => n + p.frames.all.length, 0);
  let step = 0, decoded: (() => void) | undefined;

  const until = async (n: number) => { while (waiting() < n && !closed) await new Promise<void>((go) => { wake = go; }); };
  const t0 = performance.now();
  const link = createServer();
  const done = new Promise<void>((finish, fail) => {
    link.on("connection", (c) => {
      let text = "";
      const lines: string[] = [];
      let busy = false;
      c.on("error", () => {});
      c.on("data", (d) => { text += d; const l = text.split("\n"); text = l.pop()!; for (const x of l) if (x === "W") decoded!(); else lines.push(x); if (!busy) { busy = true; pump().then(() => { busy = false; }, fail); } });
      const pump = async () => { for (let l; (l = lines.shift()) !== undefined; ) await line(l); };
      const line = async (l: string) => {
        const p = l.split(" ");
        if (p[0] === "N") return say(`  ${side}: ${l.slice(2)} (${((performance.now() - t0) / 1000).toFixed(0)} s)`);
        if (p[0] === "F") return void families.push({ id: p[1], calls: +p[2], ms: +p[3] / 1e6 });
        if (p[0] === "B") return void (blood[p[1]] = +p[2]);
        if (p[0] === "E") {
          const threads: Record<string, number> = {};
          for (const [id, [job, ms]] of threadCpu(server.pid, seenCpu)) threads[job] = (threads[job] ?? 0) + ms - (before!.get(id)?.[1] ?? 0);
          threads["threads that ended"] = +p[4] / 1e6 - Object.values(threads).reduce((a, b) => a + b, 0);
          session = { startMs, lifeMs: 0, threads, startThreads: byJob(before!), ticks: tickMs.length, serverMs: +p[1] / 1e6, networkMs: +p[2] / 1e6, wallMs: +p[3] / 1e6, processMs: +p[4] / 1e6, bytes: players.reduce((n, p) => n + p.frames.bytes, 0) };
          c.write("\n");
          return finish();
        }
        const tick = +p[1];
        if (leftAt === undefined) await until(+p[2] - seen);
        if (closed && leftAt === undefined) throw new Error(`${side}: the server closed the player's connection at tick ${tick}: ${closed}`);
        if (players[0].game) tickMs.push(+p[3] / 1e6);
        const fresh = players.map((q) => q.frames.all.splice(0));
        for (const [i, q] of players.entries()) {
          seen += fresh[i].length;
          for (const f of fresh[i]) q.digest.packet(tick, f);
          q.digest.endTick();
        }
        let answers: Buffer[][] = players.map(() => []), stop = false;
        if (input) { for (const [, f, i = 0] of given.get(tick) ?? []) answers[i] = f.map((b) => Buffer.from(b, "base64")); stop = tick === last; }
        else if (tick >= START && leftAt === undefined) {
          for (const [i, q] of players.entries()) {
            if (tick === START + i * APART) { const up = q.bot!.start(); q.heard.connect(); await up; }
            for (const f of fresh[i]) q.bot!.framer.feed(f);
          }
          if (closed) throw new Error(`a player left at tick ${tick}: ${closed}`);
          if (players.every((q) => q.bot!.spawned)) stop = s.script(players.map((q) => q.bot!), step++) === "stop";
          answers = players.map((q) => q.out.splice(0));
          if (!stop) for (const [i, a] of answers.entries()) if (a.length) recorded.push([tick, a.map((b) => b.toString("base64")), ...(i ? [i] as const : [])]);
        }
        if (leftAt !== undefined) return void c.write(tick >= leftAt + 5 ? "S\n" : `G ${sent}\n`);
        if (stop) {
          if (!input) recorded.push([tick, []]);
          leftAt = tick;
          for (const q of players) q.game!.destroy();
          return void c.write(`G ${sent} left\n`);
        }
        if (answers.some((a) => a.length) && !before) { before = new Map(threadCpu(server.pid, seenCpu)); startMs = [...before.values()].reduce((n, [, ms]) => n + ms, 0); }
        for (const [i, q] of players.entries()) {
          if (!answers[i].length) continue;
          if (!q.game) {
            const game = q.game = connect({ host: "127.0.0.1", port, noDelay: true });
            game.on("data", (d) => { q.frames.feed(d); wake?.(); });
            game.on("error", (e) => { closed ||= e.message; wake?.(); });
            game.on("close", () => { closed ||= "closed"; wake?.(); });
            await new Promise<void>((go) => game.once("connect", go));
          }
          for (const b of answers[i]) q.game.write(b);
          sent += answers[i].length;
          if (players.length > 1) { const done = new Promise<void>((go) => { decoded = go; }); c.write(`W ${sent}\n`); await done; }
        }
        c.write(`G ${sent}\n`);
      };
    });
  });
  const control = await new Promise<number>((go) => link.listen(0, "127.0.0.1", () => go((link.address() as any).port)));
  const args = [
    "-Xms5G", "-Xmx5G", `--patch-module=java.base=${h.base}`, "-Xshare:auto", `-Dsession.port=${control}`, "-Djava.util.concurrent.ForkJoinPool.common.parallelism=0",
    "-Dhttp.proxyHost=127.0.0.1", "-Dhttp.proxyPort=9", "-Dhttps.proxyHost=127.0.0.1", "-Dhttps.proxyPort=9", // no mod fetches anything
    "-Dneoforge.readTimeout=3600", // it counts real seconds: a player who stands still through a slow stretch would be dropped
    // 218 mods: of a start's CPU, 32 s went to a symbol table that starts far too small for that many classes, and 16 s to collections that mods ask for
    // by hand or that class metadata sets off. (The light compiler alone, C1, starts cheaper but plays at under half the speed.)
    ...(s.pack === "large" ? ["-Dsession.large=true", "-XX:+UseParallelGC", "-XX:ParallelGCThreads=4", "-Xmn3g", "-XX:+UnlockExperimentalVMOptions", "-XX:SymbolTableSize=2097152", "-XX:+DisableExplicitGC", "-XX:MetaspaceSize=1500m"] : []),
    ...(process.env.MCHYPER_SESSION_JAVA ?? "").split(" ").filter(Boolean).map((x) => x.replace("SIDE", side)), // a profiler, say
    ...(dropin ? [`-javaagent:${h.agent}=watch`, `-javaagent:${dropin}=out=${join(dir, "mc-hyper")}${process.env.MCHYPER_SESSION_OPTIONS ? "," + process.env.MCHYPER_SESSION_OPTIONS : ""}`] : []), `-javaagent:${h.agent}`,
    `@libraries/net/neoforged/neoforge/${pack().neoforge}/unix_args.txt`, "nogui",
  ];
  const console_ = openSync(join(dir, "server.log"), "w");
  const server = Bun.spawn([h.java, ...args], { cwd: dir, stdin: "pipe", stdout: console_, stderr: console_ });
  let crash = "";
  polling = setInterval(() => {
    threadCpu(server.pid, seenCpu);
    const reports = join(dir, "crash-reports"), report = existsSync(reports) ? readdirSync(reports)[0] : undefined;
    if (report && !crash) { crash = join(reports, report); setTimeout(() => server.kill("SIGKILL"), 2000); } // mods' own threads keep a crashed server alive
  }, 100);
  const died = server.exited.then((code) => { if (!session) throw new Error(`${side}: the server exited (${code}) before the session ended; see ${crash || join(dir, "server.log")}\n${readFileSync(join(dir, "server.log"), "utf8").split("\n").slice(-12).join("\n")}`); });
  try { await Promise.race([done, died]); if (!(await Promise.race([server.exited.then(() => true), Bun.sleep(5000)]))) server.kill("SIGTERM"); /* all is saved; mods' own threads keep it alive */ await server.exited; session!.lifeMs = Number(server.resourceUsage()!.cpuTime.total) / 1e3; } catch (e) { server.kill("SIGKILL"); throw e; } finally { clearInterval(polling); for (const q of players) q.game?.destroy(); link.close(); closeSync(console_); closeSync(log.text); closeSync(log.bodies); }
  const saved = readSaved(join(dir, "world"), s.pack === "large");
  return { packets: Object.assign({}, ...players.map((q) => q.digest.packets())), ticks: players[0].digest.ticks.map((_, i) => players.map((q) => q.digest.ticks[i]).join("")), ...saved, families, blood, session: session!, tickMs, input: input ?? recorded };
}

// ---- what was saved ------------------------------------------------------------------------------------------------------------------------
/** NBT with every compound's names in order: two saves of the same data are the same bytes. */
function canonical(raw: Buffer): Buffer {
  let o = 0;
  const SIZE = [0, 1, 2, 4, 8, 4, 8];
  const value = (t: number): Buffer => {
    const s = o;
    if (t <= 6) { o += SIZE[t]; return raw.subarray(s, o); }
    if (t === 8) { o += 2 + raw.readUInt16BE(o); return raw.subarray(s, o); }
    if (t === 7 || t === 11 || t === 12) { o += 4 + raw.readInt32BE(o) * (t === 7 ? 1 : t === 11 ? 4 : 8); return raw.subarray(s, o); }
    if (t === 9) {
      const et = raw[o], n = raw.readInt32BE(o + 1);
      o += 5;
      const parts = [raw.subarray(s, o)];
      for (let i = 0; i < n; i++) parts.push(value(et));
      return Buffer.concat(parts);
    }
    if (t !== 10) throw new Error(`bad NBT tag ${t}`);
    const all: [string, Buffer][] = [];
    for (;;) {
      const ct = raw[o], from = o++;
      if (ct === 0) break;
      o += 2 + raw.readUInt16BE(o);
      const name = raw.subarray(from, o);
      all.push([name.toString("latin1", 3), Buffer.concat([name, value(ct)])]);
    }
    all.sort(([a], [b]) => (a < b ? -1 : 1));
    return Buffer.concat([...all.map(([, b]) => b), Buffer.of(0)]);
  };
  const root = raw[o++];
  o += 2 + raw.readUInt16BE(o);
  return value(root);
}

/** A chunk that is not finished has a status other than full. */
const finished = (nbt: Buffer) => { const at = nbt.indexOf("\x08\0\x06Status", 0, "latin1"); return at < 0 || nbt.toString("latin1", at + 11, at + 11 + nbt.readUInt16BE(at + 9)) === "minecraft:full"; };

/** level.dat keeps when the world was last played. That is on the harness's counted clock, which goes a few hundred ms further
 * on one machine than on another over the same session, so it is no part of the outcome. */
const undated = (nbt: Buffer) => { const at = nbt.indexOf("\x04\0\x0aLastPlayed", 0, "latin1"); if (at >= 0) nbt.fill(0, at + 13, at + 21); return nbt; };

/** `edges`: land no player was near enough to is left half made as the server stops, and how many steps it got is a matter of the order of work,
 * which the drop-in may change. Of such a chunk only that it was begun and not finished is kept; the small pack's recordings are from before. */
function readSaved(world: string, edges: boolean): Pick<Result, "saved" | "savedEach"> {
  const each: Record<string, string> = {}, kinds: Record<string, string[]> = {};
  const put = (kind: string, id: string, b: Buffer) => { const h = sha(b); each[`${kind} ${id}`] = h; (kinds[kind] ??= []).push(`${id} ${h}`); };
  const walk = (dir: string) => {
    for (const e of readdirSync(dir, { withFileTypes: true }).sort((a, b) => (a.name < b.name ? -1 : 1))) {
      const file = join(dir, e.name), rel = relative(world, file);
      if (e.isDirectory()) { walk(file); continue; }
      if (e.name === "session.lock" || e.name.endsWith("_old") || e.name.endsWith(".mcc")) continue;
      if (e.name.endsWith(".mca")) {
        const b = readFileSync(file), [, rx, rz] = e.name.split(".").map(Number), kind = relative(world, dir).replaceAll("/", ".");
        for (let i = 0; b.length >= 8192 && i < 1024; i++) {
          const at = (b.readUInt32BE(i * 4) >>> 8) * 4096;
          if (!at) continue;
          if (b[at + 4] !== 2) throw new Error(`${rel}: chunk stored as ${b[at + 4]}, expected zlib`);
          const nbt = inflateSync(b.subarray(at + 5, at + 4 + b.readUInt32BE(at)));
          put(kind, `${rx * 32 + (i & 31)},${rz * 32 + (i >> 5)}`, edges && !finished(nbt) ? Buffer.from("not finished") : canonical(nbt));
        }
      } else if (/\.dat$|\.nbt$/.test(e.name)) {
        const b = readFileSync(file);
        const nbt = canonical(b[0] === 0x1f ? gunzipSync(b) : b);
        if (rel === "level.dat") put("level", rel, undated(nbt));
        else put(rel.includes("playerdata") ? "player" : "data", rel, nbt);
      } else put("files", rel, readFileSync(file));
    }
  };
  walk(world);
  return { savedEach: each, saved: Object.fromEntries(Object.entries(kinds).sort(([a], [b]) => (a < b ? -1 : 1)).map(([k, v]) => [k, { n: v.length, hash: sha(v.sort().join("\n")) }])) };
}

// ---- commands -----------------------------------------------------------------------------------------------------------------------------
function differences(a: Outcome, b: Outcome): string[] {
  const out: string[] = [];
  const part = a.ticks.findIndex((t, i) => t !== b.ticks[i]);
  if (part >= 0 || a.ticks.length !== b.ticks.length) out.push(`first different tick: ${part} of ${a.ticks.length} and ${b.ticks.length}`);
  for (const what of ["packets", "saved"] as const) for (const k of new Set([...Object.keys(a[what]), ...Object.keys(b[what])]))
    if (a[what][k]?.hash !== b[what][k]?.hash) {
      const parts = what === "saved" ? Object.keys({ ...a.savedEach, ...b.savedEach }).filter((e) => e.startsWith(k + " ") && a.savedEach[e] !== b.savedEach[e]) : [];
      out.push(`${what} ${k}: ${a[what][k]?.n ?? 0} and ${b[what][k]?.n ?? 0}${parts.length ? `, ${parts.length} differ: ${parts.slice(0, 3).map((e) => e.slice(k.length + 1)).join(" ")}` : ""}`);
    }
  return out;
}

const table = (a: Result, b: Result, an: string, bn: string) => {
  const row = (id: string, calls: string, x: number, y: number) => console.log(`${id.padEnd(28)} ${calls.padStart(9)} ${x.toFixed(1).padStart(11)} ${y.toFixed(1).padStart(11)} ${(x / y).toFixed(2).padStart(8)}x`);
  console.log(`${"CPU ms".padEnd(28)} ${"calls".padStart(9)} ${an.padStart(11)} ${bn.padStart(11)} ${"speed-up".padStart(9)}`);
  for (const f of a.families) row(f.id, String(f.calls), f.ms, b.families.find((g) => g.id === f.id)?.ms ?? NaN);
  row("server thread", `${a.session.ticks} t`, a.session.serverMs, b.session.serverMs);
  row("network threads", "", a.session.networkMs, b.session.networkMs);
  for (const k of new Set([...Object.keys(a.session.threads), ...Object.keys(b.session.threads)])) if (!/^(server|network) thread/.test(k)) row(k, "", a.session.threads[k] ?? 0, b.session.threads[k] ?? 0);
  row("WHOLE PROCESS", "", a.session.processMs, b.session.processMs);
  for (const k of new Set([...Object.keys(a.session.startThreads), ...Object.keys(b.session.startThreads)])) row(`start: ${k}`, "", a.session.startThreads[k] ?? 0, b.session.startThreads[k] ?? 0);
  row("START, before joining", "", a.session.startMs, b.session.startMs);
  row("launch to exit", "", a.session.lifeMs, b.session.lifeMs);
  row("wall clock", "", a.session.wallMs, b.session.wallMs);
};

const load = (name: string): Input => JSON.parse(gunzipSync(readFileSync(join(recording(name), "input.json.gz"))).toString());
type Outcome = Pick<Result, "packets" | "ticks" | "saved" | "savedEach">;
const outcome = (name: string): Outcome => JSON.parse(gunzipSync(readFileSync(join(recording(name), "outcome.json.gz"))).toString());

/** What the drop-in says it did: a session that matches because the engine was off proves nothing. */
interface Engine { id: string; state: string; calls: number; verified: number; mismatches: number; stockFallbacks: number }
const engines = (side: string): Engine[] => JSON.parse(readFileSync(join(RUNS, side, "mc-hyper", "manifest.json"), "utf8")).shadow;

/** Work that has to run in Blood, and the library's entry points that do it. The harness counts the entries; what the drop-in says about itself scores nothing. */
const BLOOD: Record<Work, string[]> = {
  terrain: ["TerrainNative.blocks"], biomes: ["ClimateTreeNative.search"], lighting: ["LightNative.increases"], "packet-and-chunk-compression": ["Native.compress"], "packet-and-chunk-decompression": ["Native.decompress"],
  "who-sees-whom": ["SweepNative.need"], "packets-in-batches": ["WireNative.frames"], movement: ["MoveNative.step", "MoveNative.standsOn"], "block-collision": ["CollideNative.blocks"],
  "entity-search": ["NearNative.find"], "path-search": ["PathNative.find"], surroundings: ["AroundNative.look", "AroundNative.inPlane"], "spawning-and-random-ticks": ["TickNative.run"],
};
const FAMILIES = ["packet-compress", "packet-decompress", "entity-tracking", "chunk-load", "chunk-save", "lighting", "terrain", "biomes"];

/** `plain` only where plain Java runs beside the drop-in, for speed and to show that the recording still repeats. */
interface Score { name: string; at: string; load: number; plain?: Result; dropin: Result; engines: Engine[]; plainDiffers: string[]; dropinDiffers: string[] }

/** Everything a score depends on, except the clock. */
function scoreKey(): string {
  const files = Bun.spawnSync(["git", "ls-files", "-co", "--exclude-standard", "--", "agent", "blood-dropin", "tools/bot"], { cwd: ROOT }).stdout.toString().split("\n")
    .filter((f) => f && !f.endsWith(".md") && !f.startsWith("agent/bench/") && !f.startsWith("agent/src/test/") && existsSync(join(ROOT, f))).sort();
  return sha(files.map((f) => `${f} ${sha(readFileSync(join(ROOT, f)))}`).join("\n") + ["MCHYPER_JAR", "MCHYPER_SESSION_OPTIONS", "MCHYPER_SESSION_JAVA"].map((v) => process.env[v] ?? "").join("\0"));
}

/** Same outcome as plain Java, or not. It is a gate and worth no points: a drop-in that does nothing passes it. */
function gate(s: Score): { pass: boolean; why: string[] } {
  const why = [...s.plainDiffers.map((d) => `plain Java does not repeat the recording: ${d}`), ...s.dropinDiffers.map((d) => `drop-in: ${d}`), ...s.engines.filter((e) => e.mismatches).map((e) => `${e.id}: its own check found ${e.mismatches} wrong answers`)];
  return { pass: why.length === 0, why };
}

/** Work the harness saw Blood do. Nothing counts in a session whose gate fails, and a drop-in that does nothing gets 0. */
const features = (s: Score): { id: string; pass: boolean }[] => SESSIONS[s.name].blood.map((id) => ({ id: `${s.name}.blood-ran.${id}`, pass: gate(s).pass && BLOOD[id].every((entry) => (s.dropin.blood[entry] ?? 0) > 0) }));

/** The real ratios against plain Java, never a pass or a fail: the whole process first, then what it is made of. The client has no recording yet, and says so. */
function speed(s: Score & { plain: Result }) {
  const of = (plain: number, dropin: number) => ({ plainMs: Math.round(plain), dropinMs: Math.round(dropin), ratio: dropin > 0 ? +(plain / dropin).toFixed(3) : null });
  const a = s.plain.session, b = s.dropin.session, ms = (r: Result, id: string) => r.families.find((f) => f.id === id)?.ms ?? 0;
  return {
    unit: "CPU ms, one run, both sides at the same time", pack: `${Object.keys(pack().mods).length} of ATM10's mods, not the full pack`,
    server: { wholeProcess: of(a.processMs, b.processMs), launchToExit: of(a.lifeMs, b.lifeMs), beforeJoining: of(a.startMs, b.startMs), serverThread: of(a.serverMs, b.serverMs), networkThreads: of(a.networkMs, b.networkMs),
      threads: Object.fromEntries(Object.keys({ ...a.threads, ...b.threads }).map((k) => [k, of(a.threads[k] ?? 0, b.threads[k] ?? 0)])), families: Object.fromEntries(FAMILIES.map((id) => [id, of(ms(s.plain, id), ms(s.dropin, id))])) },
    familiesNote: "CPU of the calling thread inside the game's method; work moved to other threads shows only in wholeProcess", client: null, notMeasured: ["client", "a server on its normal threads", "full pack", "Windows", "Fabric and Forge", "other versions"],
  };
}

/** The jar under test: built from this checkout, unless MCHYPER_JAR names another. */
async function dropinJar(): Promise<string> {
  if (process.env.MCHYPER_JAR) return resolve(process.env.MCHYPER_JAR);
  await $`${process.execPath} ${join(import.meta.dir, "build.ts")} build`.quiet();
  return join(ROOT, "build", "mc-hyper.jar");
}

/** One command at a time in a checkout: a second would wipe the first's folder. Other checkouts have folders of their own and run beside it.
 * The kernel holds the name while this process lives, however it ends. */
let held: ReturnType<typeof createServer> | undefined;
async function alone() {
  for (let told = false; ; await Bun.sleep(500)) {
    const lock = createServer();
    if (await new Promise<boolean>((go, fail) => { lock.once("error", (e: any) => (e.code === "EADDRINUSE" ? go(false) : fail(e))); lock.listen({ path: `\0mc-hyper-dropin-session-${basename(RUNS)}` }, () => go(true)); })) return void (held = lock.unref());
    if (!told) say("another session is running in this checkout; waiting for it to end");
    told = true;
  }
}

/** A side that derails (its answers no longer fit what the recorded players sent) or crashes fails, and has no score. */
async function measure(name: string, jar: string): Promise<Score & { broke: boolean }> {
  const input = load(name), load0 = loadavg()[0];
  let broke = false;
  const side = async (which: string, jar?: string): Promise<[Result, string[]]> => {
    try {
      const { input: _, ...r } = await run(which, name, jar, input);
      return [r, differences(outcome(name), r)];
    } catch (e: any) {
      broke = true;
      return [{ packets: {}, ticks: [], saved: {}, savedEach: {}, families: [], blood: {}, tickMs: [], session: { ticks: 0, serverMs: 0, networkMs: 0, wallMs: 0, processMs: 0, bytes: 0, startMs: 0, lifeMs: 0, threads: {}, startThreads: {} } }, [`did not finish: ${e.message}`]];
    }
  };
  const [[dropin, dropinDiffers], plain] = await Promise.all([side("dropin", jar), SESSIONS[name].paired ? side("plain") : undefined]);
  const score = { name, at: new Date().toISOString(), load: load0, plain: plain?.[0], dropin, engines: existsSync(join(RUNS, `dropin-${name}`, "mc-hyper", "manifest.json")) ? engines(`dropin-${name}`) : [], plainDiffers: plain?.[1] ?? [], dropinDiffers, broke };
  for (const [which, differs] of [["dropin", dropinDiffers], ["plain", score.plainDiffers]] as const) if (!differs.length) tidy(which, name);
  return score;
}

/** A replay that matched has nothing left to look at: its world and packets are 30 to 130 MB. One that did not stays, to be read. */
const tidy = (side: string, name: string) => rmSync(join(RUNS, `${side}-${name}`), { recursive: true, force: true });

const packetsOf = (r: Pick<Result, "packets">) => Object.values(r.packets).reduce((k, p) => k + p.n, 0);
function print(s: Score) {
  const all = features(s), same = gate(s);
  console.log(`\n== ${s.name}: ${SESSIONS[s.name].what}\nmeasured ${s.at} on ${cpus().length} threads at load ${s.load.toFixed(1)}${s.plain ? ", both sides at the same time" : ""}`);
  if (s.plain) console.log(`plain Java against the recording: ${s.plainDiffers.join("; ") || `identical, ${packetsOf(s.plain)} packets and ${Object.keys(s.plain.savedEach).length} saved records`}`);
  console.log(`drop-in against the recording:    ${s.dropinDiffers.join("; ") || `identical, ${packetsOf(s.dropin)} packets and ${Object.keys(s.dropin.savedEach).length} saved records`}\n`);
  if (s.plain) table(s.plain, s.dropin, "plain Java", "drop-in");
  console.log(`${"what the drop-in says itself".padEnd(34)} ${"calls".padStart(9)} ${"compared".padStart(9)} ${"wrong".padStart(6)} ${"left to the game".padStart(17)}`);
  for (const e of s.engines) console.log(`${e.id.padEnd(34)} ${String(e.calls).padStart(9)} ${String(e.verified).padStart(9)} ${String(e.mismatches).padStart(6)} ${String(e.stockFallbacks).padStart(17)}`);
  if (s.plain) { const w = speed(s as Score & { plain: Result }).server.wholeProcess; console.log(`\nspeed, whole server process: ${w.ratio}x plain Java (${w.plainMs} -> ${w.dropinMs} CPU ms). Client: not measured.`); }
  console.log(`same outcome as plain Java: ${same.pass ? "PASS" : `FAIL\n  ${same.why.join("\n  ")}`}`);
  console.log(`work the harness saw Blood do: ${all.filter((f) => f.pass).length} of ${all.length}${all.some((f) => !f.pass) ? `; not: ${all.filter((f) => !f.pass).map((f) => f.id).join(", ")}` : ""}`);
  for (const [k, n] of Object.entries(s.dropin.blood)) console.log(`  ${k.padEnd(28)} ${String(n).padStart(9)} calls`);
}

const cmd = process.argv[2], named = process.argv.slice(3).filter((a) => !a.startsWith("--"));
if (cmd !== "channels") for (const n of cmd === "part" ? named.slice(0, 1) : named) if (!SESSIONS[n]) throw new Error(`no session ${n}: ${Object.keys(SESSIONS).join(", ")}`);
if (cmd === "record") {
  if (named.length !== 1) throw new Error("say which session to record");
  const [name] = named;
  await alone();
  const r = await run("record", name, undefined, undefined);
  mkdirSync(recording(name), { recursive: true });
  writeFileSync(join(recording(name), "input.json.gz"), gzipSync(JSON.stringify(r.input), { level: 9 }));
  const { packets, ticks, saved, savedEach } = r;
  writeFileSync(join(recording(name), "outcome.json.gz"), gzipSync(JSON.stringify({ packets, ticks, saved, savedEach }), { level: 9 }));
  console.log(`recorded ${r.session.ticks} ticks, ${r.input.reduce((n, [, f]) => n + f.length, 0)} packets in, ${packetsOf(r)} out, ${(r.session.wallMs / 1000).toFixed(1)} s; load ${loadavg()[0].toFixed(1)}`);
  table(r, r, "plain", "plain");
} else if (cmd === "control" || cmd === "dropin") {
  if (named.length !== 1) throw new Error("say which session to replay");
  const [name] = named;
  await alone();
  const { input: _, ...r } = await run(cmd, name, cmd === "dropin" ? await dropinJar() : undefined, load(name));
  const differs = differences(outcome(name), r);
  console.log(differs.join("\n") || `${cmd === "dropin" ? "the drop-in" : "plain Java"} repeats the recording exactly`);
  if (cmd === "dropin") {
    for (const e of engines(`dropin-${name}`)) if (e.mismatches || e.state !== "active") console.log(`${e.id}: ${e.state}, ${e.mismatches} wrong`);
    for (const [k, n] of Object.entries(r.blood)) console.log(`  ${k.padEnd(28)} ${String(n).padStart(9)} calls`);
  }
  table(r, r, cmd, cmd);
  if (!differs.length) tidy(cmd, name);
} else if (cmd === "part") {
  // For the recorder: where do two plain runs part? `part <session> one`, then `part <session> two`: each plays up to a tick and writes down every random draw.
  const name = named[0], side = process.argv.slice(3).filter((a) => a === "one" || a === "two")[0] ?? "one", upTo = +(process.argv.slice(3).find((a) => a.startsWith("--ticks="))?.slice(8) ?? 80);
  process.env.MCHYPER_SESSION_JAVA = `${process.env.MCHYPER_SESSION_JAVA ?? ""} -Dsession.trace=${upTo}`;
  await alone();
  const { input: _, ...r } = await run(side, name, undefined, [...load(name).filter(([t]) => t < upTo), [upTo, []]]);
  const kept = (which: string) => join(RUNS, `${which}-${name}`, "result.json"), log = (which: string, what: string) => readFileSync(join(RUNS, `${which}-${name}`, what), "utf8").split("\n");
  writeFileSync(kept(side), JSON.stringify(r));
  const other = side === "one" ? "two" : "one";
  if (!existsSync(kept(other))) console.log(`now: part ${name} ${other}`);
  else {
    console.log(differences(JSON.parse(readFileSync(kept("one"), "utf8")), JSON.parse(readFileSync(kept("two"), "utf8"))).join("\n") || "the same");
    for (const what of ["draws.log", "tasks.log"]) {
      const x = log("one", what), y = log("two", what), at = x.findIndex((l, i) => l !== y[i]);
      console.log(at < 0 ? `${what}: the same ${x.length} lines` : `${what} parts at line ${at + 1} of ${x.length} and ${y.length}\n${x.slice(Math.max(0, at - 2), at + 3).join("\n")}\n--\n${y.slice(at, at + 3).join("\n")}`);
    }
    console.log("outside.log in each folder names the threads that gave the game work");
  }
} else if (cmd === "score") {
  const json = process.argv.includes("--json"), key = scoreKey(), wanted = named.length ? named : Object.keys(SESSIONS).filter((n) => (SESSIONS[n].pack === "large") === process.argv.includes("--large")), began = performance.now();
  const file = (name: string) => join(CACHE, "scores", `${key}-${name}.json`), scores = new Map<string, Score & { broke?: boolean }>();
  const known = () => { if (!process.argv.includes("--fresh")) for (const n of wanted) if (!scores.has(n) && existsSync(file(n))) scores.set(n, JSON.parse(readFileSync(file(n), "utf8"))); };
  const left = () => wanted.filter((n) => !scores.has(n));
  known();
  if (left().length) {
    await alone();
    known(); // whoever ran before us may have measured the same
  }
  if (left().length) {
    const jar = await dropinJar();
    mkdirSync(join(CACHE, "scores"), { recursive: true });
    // Two servers at a time: a paired session's two sides, or two sessions. A command ends within five minutes, so what does not fit is for the next one.
    for (let took = 0; left().length && (!took || (performance.now() - began + took) / 1000 < 285); ) {
      const from = performance.now(), first = left()[0], both = SESSIONS[first].paired || SESSIONS[first].pack === "large" ? [first] : left().filter((n) => !SESSIONS[n].paired && SESSIONS[n].pack !== "large").slice(0, 2);
      for (const s of await Promise.all(both.map((n) => measure(n, jar)))) {
        scores.set(s.name, s);
        if (!s.broke) writeFileSync(file(s.name), JSON.stringify(s)); // a crash may be the machine's: measure again next time
      }
      took = performance.now() - from;
    }
  }
  const done = wanted.flatMap((n) => scores.get(n) ?? []), broken = done.filter((s) => s.broke), all = done.flatMap(features), matched = all.filter((f) => f.pass).length;
  const why = done.flatMap((s) => gate(s).why.map((w) => `${s.name}: ${w}`)), same = { pass: !why.length, why };
  const missing = left().length ? `${done.length} of ${wanted.length} sessions measured; run it again for ${left().join(", ")}` : "";
  if (!json) for (const s of done) if (!s.broke) print(s);
  if (broken.length || missing) {
    if (missing) why.push(missing);
    console.log(json ? JSON.stringify({ product: "Hyper MC drop-in", finished: false, gate: { pass: false, why } }) : `\nNOT FINISHED, so there is no score:\n  ${why.join("\n  ")}`);
  } else if (json) {
    const timed = done.find((s) => s.plain);
    console.log(JSON.stringify({ product: "Hyper MC drop-in", gate: same, matched, total: all.length, features: all, speed: timed ? speed(timed as Score & { plain: Result }) : null }));
  } else console.log(`\nHyper MC drop-in: ${matched} of ${all.length} kinds of work seen in Blood over ${done.length} session${done.length > 1 ? "s" : ""}; same outcome as plain Java: ${same.pass ? "yes" : "NO"}`);
  if (broken.length || missing || !same.pass || matched < all.length) process.exitCode = 1;
} else if (cmd === "channels") {
  const which: PackName = process.argv.includes("--large") ? "large" : "small";
  await alone();
  // Which network channels a real client of this pack would declare: asked once of the running server, kept in channels.json.
  const dir = serverFolder("channels", 1, which), port = await freePort(), log = openSync(join(dir, "server.log"), "w"), text = () => readFileSync(join(dir, "server.log"), "utf8");
  writeFileSync(join(dir, "server.properties"), PROPERTIES(port));
  const server = Bun.spawn([jdk(21), "-Xmx5G", `@libraries/net/neoforged/neoforge/${pack().neoforge}/unix_args.txt`, "nogui"], { cwd: dir, stdin: "pipe", stdout: log, stderr: log });
  try {
    while (!text().includes("Done (")) { if (server.exitCode !== null) throw new Error("the server died"); await Bun.sleep(500); }
    say("server up");
    const channels = await discoverServerNeoforgeChannels("127.0.0.1", port, VERSION, say, harvestModsDir(join(dir, "mods"))), adhoc: string[] = [];
    for (let attempt = 0; attempt < 25; attempt++) {
      const bot = new Bot({ host: "127.0.0.1", port, name: playerName(0), version: VERSION, viewDistance: 4, chunksPerTick: 25, neoforge: channels, adhocChannels: adhoc, log: say });
      const from = text().length;
      await bot.start();
      const t0 = Date.now();
      let blocked: string | undefined;
      while (!bot.spawned && !bot.closed && !blocked && Date.now() - t0 < 30_000) { await Bun.sleep(200); blocked = text().slice(from).match(/Payload ([a-z0-9_.:/-]+) may not be sent to the client/)?.[1]; }
      say(`attempt ${attempt}: ${bot.spawned ? "joined" : blocked ? `needs ${blocked}` : bot.closeReason || "no answer"}`);
      bot.close("done");
      if (!blocked) { if (!bot.spawned) throw new Error("the player could not join"); break; }
      adhoc.push(blocked);
      await Bun.sleep(500);
    }
    const all = JSON.parse(readFileSync(join(HERE, "channels.json"), "utf8")), found = { channels: serializeNfChannels(channels), adhoc };
    writeFileSync(join(HERE, "channels.json"), JSON.stringify(which === "small" ? { ...all, ...found } : { ...all, large: found }));
  } finally { server.kill("SIGKILL"); }
} else throw new Error("say record, control or score");
