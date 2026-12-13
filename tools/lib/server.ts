// Starts a real Minecraft server inside a systemd --user cgroup scope, talks to it over RCON, and always stops it
// (stop command, then SIGTERM to the scope, then SIGKILL) — on success, on error, and on Ctrl-C via the cleanup registry.
import { connect } from "node:net";
import { existsSync, mkdirSync, symlinkSync, readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { $ } from "bun";
import { reservePort, releasePort } from "./lock.ts";

const cleanups = new Set<() => Promise<void>>();
let exiting = false;
export function onCleanup(fn: () => Promise<void>) { cleanups.add(fn); return () => cleanups.delete(fn); }
export async function runCleanups() { for (const fn of [...cleanups].reverse()) { try { await fn(); } catch (e) { console.error("cleanup:", e); } cleanups.delete(fn); } }
for (const sig of ["SIGINT", "SIGTERM", "SIGHUP"] as const)
  process.on(sig, async () => {
    if (exiting) return;
    exiting = true;
    console.error(`\n${sig}: stopping everything this run started`);
    await runCleanups();
    process.exit(130);
  });

/** Ports this track owns (25565-25799); refuses any port a process already listens on. */
/** A free (game, RCON) port pair. Range: MCHYPER_PORTS=lo-hi if set (each track has its own: Track 3 25600–25799,
 * Track 4 26000–26599), else 25600–25799. */
export async function freePort(
  from = Number(process.env.MCHYPER_PORTS?.split("-")[0] ?? 25600),
  to = Number(process.env.MCHYPER_PORTS?.split("-")[1] ?? 25799),
): Promise<number> {
  if (!(from > 1024 && to >= from + 1)) throw new Error(`bad MCHYPER_PORTS ${process.env.MCHYPER_PORTS}; want lo-hi`);
  const used = new Set((await $`ss -Hltn`.text()).split("\n").map((l) => Number(l.trim().split(/\s+/)[3]?.split(":").pop())));
  // a pair is free if nothing listens on it now and no live bench/oracle process has reserved it (it may not be bound yet)
  for (let p = from; p <= to; p += 2) if (!used.has(p) && !used.has(p + 1) && reservePort(p)) return p;
  throw new Error(`no free port pair in ${from}-${to}`);
}

export interface ScopeOpts { unit: string; cpuQuotaPct: number; memoryMaxMb: number }

/** Whether this machine has a systemd user session. Sandboxes (Colab, containers) don't: there a server runs as a plain
 * child process, uncapped (the sandbox is the cap), measured from /proc, and killed by pid. */
let userSystemd: boolean | undefined;
export const hasUserSystemd = () => (userSystemd ??= Bun.spawnSync(["systemctl", "--user", "show-environment"], { stdout: "ignore", stderr: "ignore" }).exitCode === 0);
const unscoped = new Map<string, number>(); // unit -> pid, without systemd

/** Spawns argv inside `systemd-run --user --scope` so CPU/RAM are capped and every child dies with the scope. */
export function spawnScoped(argv: string[], s: ScopeOpts, opts: { cwd: string; stdout?: any; stderr?: any; stdin?: "ignore" | "pipe"; env?: Record<string, string> }) {
  const full = hasUserSystemd() ? ["systemd-run", "--user", "--scope", "--quiet", `--unit=${s.unit}`, "-p", `CPUQuota=${s.cpuQuotaPct}%`, "-p", `MemoryMax=${s.memoryMaxMb}M`, "-p", "MemorySwapMax=0", ...argv] : argv;
  const proc = Bun.spawn(full, { cwd: opts.cwd, stdout: opts.stdout ?? "pipe", stderr: opts.stderr ?? "pipe", stdin: opts.stdin ?? "ignore", env: { ...process.env, ...opts.env } });
  if (!hasUserSystemd()) unscoped.set(s.unit, proc.pid);
  return proc;
}

export async function stopScope(unit: string) {
  if (!hasUserSystemd()) {
    const pid = unscoped.get(unit);
    for (const p of pid ? procTree(pid).reverse() : []) { try { process.kill(p, "SIGKILL"); } catch {} }
    unscoped.delete(unit);
    return;
  }
  await $`systemctl --user stop ${unit}.scope`.quiet().nothrow();
  await $`systemctl --user reset-failed ${unit}.scope`.quiet().nothrow();
}

/** A process and all its descendants, from /proc. */
export function procTree(pid: number): number[] {
  const out = [pid];
  for (const t of (() => { try { return readdirSync(`/proc/${pid}/task`); } catch { return []; } })())
    for (const c of (() => { try { return readFileSync(`/proc/${pid}/task/${t}/children`, "utf8").split(" ").filter(Boolean).map(Number); } catch { return []; } })())
      out.push(...procTree(c));
  return out;
}

/** The java process's pid inside a scope (systemd-run exec()s, so the spawned pid is the JVM; this double-checks via cgroup). */
export async function scopePids(unit: string): Promise<number[]> {
  if (!hasUserSystemd()) { const p = unscoped.get(unit); return p ? procTree(p) : []; }
  const cg = (await $`systemctl --user show -p ControlGroup --value ${unit}.scope`.quiet().nothrow().text()).trim();
  if (!cg) return [];
  const f = `/sys/fs/cgroup${cg}/cgroup.procs`;
  return existsSync(f) ? readFileSync(f, "utf8").split("\n").filter(Boolean).map(Number) : [];
}

export class Rcon {
  private sock: any;
  private buf = Buffer.alloc(0);
  private waiters = new Map<number, (s: string) => void>();
  private nextId = 1;
  private constructor() {}

  static async connect(port: number, password: string): Promise<Rcon> {
    const r = new Rcon();
    await new Promise<void>((res, rej) => {
      r.sock = connect({ host: "127.0.0.1", port }, () => res());
      r.sock.on("error", rej);
      r.sock.on("data", (d: Buffer) => r.onData(d));
    });
    const ok = await r.request(3, password);
    if (ok === null) throw new Error("rcon auth failed");
    return r;
  }

  private onData(d: Buffer) {
    this.buf = Buffer.concat([this.buf, d]);
    while (this.buf.length >= 4) {
      const len = this.buf.readInt32LE(0);
      if (this.buf.length < 4 + len) break;
      const id = this.buf.readInt32LE(4);
      const body = this.buf.subarray(12, 4 + len - 2).toString("utf8");
      this.buf = this.buf.subarray(4 + len);
      const w = this.waiters.get(id);
      if (w) { this.waiters.delete(id); w(body); }
      else if (id === -1) for (const [k, fn] of this.waiters) { this.waiters.delete(k); fn("\0AUTHFAIL"); }
    }
  }

  private request(type: number, body: string): Promise<string | null> {
    const id = this.nextId++;
    const b = Buffer.from(body, "utf8");
    const pkt = Buffer.alloc(14 + b.length);
    pkt.writeInt32LE(10 + b.length, 0); pkt.writeInt32LE(id, 4); pkt.writeInt32LE(type, 8); b.copy(pkt, 12);
    return new Promise((res) => { this.waiters.set(id, (s) => res(s === "\0AUTHFAIL" ? null : s)); this.sock.write(pkt); });
  }

  async cmd(c: string): Promise<string> { return (await this.request(2, c)) ?? ""; }
  close() { try { this.sock.destroy(); } catch {} }
}

export interface ServerSpec {
  id: string; // run id, also the scope unit suffix
  dir: string; // server working dir (world, logs, properties)
  java: string;
  jvmArgs: string[];
  launch: string[]; // e.g. ["-jar", jar, "nogui"] or ["@libraries/.../unix_args.txt", "nogui"]
  port: number;
  rconPort: number;
  properties: Record<string, string | number | boolean>;
  cpuQuotaPct: number;
  memoryMaxMb: number;
  links?: Record<string, string>; // name in dir -> target (shared libraries/, mods/)
  console?: boolean; // keep the server's stdin open for console(): a whole batch of commands runs in one tick there
}

export class Server {
  proc: ReturnType<typeof Bun.spawn> | null = null;
  rcon: Rcon | null = null;
  readonly unit: string;
  pid = 0;
  logLines: string[] = [];
  onLine: ((line: string) => void) | null = null; // sees every log line as it arrives
  private removeCleanup: () => void = () => {};
  private exited = false;

  constructor(public spec: ServerSpec) { this.unit = `mchyper-${spec.id}`; }

  async start(readyTimeoutMs = 15 * 60_000) {
    // after Ctrl-C/SIGTERM the cleanups stop what runs; a caller's loop must not start the next server meanwhile
    if (exiting) throw new Error("stopping: not starting another server");
    const s = this.spec;
    mkdirSync(s.dir, { recursive: true });
    for (const [name, target] of Object.entries(s.links ?? {})) if (!existsSync(join(s.dir, name))) symlinkSync(target, join(s.dir, name));
    await Bun.write(join(s.dir, "eula.txt"), "# accepted for a throwaway local benchmark server\neula=true\n");
    const props = { "server-port": s.port, "server-ip": "127.0.0.1", "online-mode": false, "enable-rcon": true, "rcon.port": s.rconPort, "rcon.password": "mchyper", ...s.properties };
    await Bun.write(join(s.dir, "server.properties"), Object.entries(props).map(([k, v]) => `${k}=${v}`).join("\n") + "\n");
    const logFile = Bun.file(join(s.dir, "console.log")).writer();
    this.removeCleanup = onCleanup(() => this.stop());
    this.proc = spawnScoped([s.java, ...s.jvmArgs, ...s.launch], { unit: this.unit, cpuQuotaPct: s.cpuQuotaPct, memoryMaxMb: s.memoryMaxMb }, { cwd: s.dir, stdout: "pipe", stderr: "pipe", stdin: s.console ? "pipe" : "ignore" });
    this.proc.exited.then(() => { this.exited = true; });
    let ready = false, failed = "";
    const pump = async (stream: ReadableStream<Uint8Array>) => {
      const dec = new TextDecoder();
      let carry = "";
      for await (const chunk of stream) {
        const text = dec.decode(chunk, { stream: true });
        logFile.write(text);
        const lines = (carry + text).split("\n");
        carry = lines.pop()!;
        for (const line of lines) {
          this.logLines.push(line);
          this.onLine?.(line);
          if (this.logLines.length > 5000) this.logLines.splice(0, 1000);
          if (/\bDone \([\d.,]+s\)!/.test(line)) ready = true;
          if (/FAILED TO BIND|Encountered an unexpected exception|Exception in server tick loop|Failed to start the minecraft server/.test(line)) failed ||= line;
        }
      }
    };
    pump(this.proc.stdout as ReadableStream<Uint8Array>);
    pump(this.proc.stderr as ReadableStream<Uint8Array>);
    const t0 = Date.now();
    while (!ready) {
      if (failed) throw new Error(`server failed: ${failed}`);
      if (this.exited) throw new Error(`server exited during start; see ${join(s.dir, "console.log")}`);
      if (Date.now() - t0 > readyTimeoutMs) throw new Error("server start timed out");
      await Bun.sleep(200);
    }
    this.pid = (await scopePids(this.unit)).find(Boolean) ?? this.proc.pid;
    this.rcon = await Rcon.connect(s.rconPort, "mchyper");
    return this;
  }

  /** Types lines on the server console (spec.console), the way an admin does; answers arrive in the log. */
  console(lines: string[]) {
    const stdin = this.proc?.stdin as import("bun").FileSink | undefined;
    if (!stdin || typeof stdin === "number") throw new Error("server started without console: true");
    stdin.write(lines.join("\n") + "\n");
    stdin.flush();
  }

  /** Waits until the log shows a line matching re (event-driven poll over the in-memory log tail). */
  async waitLog(re: RegExp, timeoutMs: number) {
    const start = this.logLines.length;
    const t0 = Date.now();
    while (Date.now() - t0 < timeoutMs) {
      for (let i = Math.max(0, start - 5); i < this.logLines.length; i++) if (re.test(this.logLines[i])) return this.logLines[i];
      if (this.exited) throw new Error("server exited");
      await Bun.sleep(100);
    }
    throw new Error(`timed out waiting for ${re}`);
  }

  async stop() {
    if (!this.proc) return;
    const proc = this.proc;
    this.proc = null;
    try {
      if (this.rcon && !this.exited) {
        await Promise.race([this.rcon.cmd("stop"), Bun.sleep(5000)]);
        this.rcon.close();
      }
      await Promise.race([proc.exited, Bun.sleep(90_000)]);
    } catch {}
    if (!this.exited) await stopScope(this.unit);
    await Promise.race([proc.exited, Bun.sleep(10_000)]);
    if (!this.exited) { try { process.kill(proc.pid, "SIGKILL"); } catch {} }
    await stopScope(this.unit);
    releasePort(this.spec.port);
    this.removeCleanup();
  }
}
