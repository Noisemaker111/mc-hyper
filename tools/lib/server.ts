// A real Minecraft (or Calcite) server as a child of the run (tools/lib/run.ts): started with its console on stdin and
// RCON, ready on "Done (", stopped by the run's one stop sequence (console `stop` -> wait while it works -> TERM -> KILL)
// on every path. Start-up fails the moment the process exits (with its exit code, OOM kills and last log lines) or stops
// making progress, never after a guessed 15- or 40-minute timeout.
import { connect, createServer } from "node:net";
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { reservePort, releasePort } from "./lock.ts";
import { RunFailure, type Child, type Run } from "./run.ts";

/** A free (game, RCON) port pair: nothing listens on either (a bind test, no `ss` needed) and no live tool reserved it.
 * Range: MCHYPER_PORTS=lo-hi if set, else 25600-25799. */
export async function freePort(
  from = Number(process.env.MCHYPER_PORTS?.split("-")[0] ?? 25600),
  to = Number(process.env.MCHYPER_PORTS?.split("-")[1] ?? 25799),
): Promise<number> {
  if (!(from > 1024 && to >= from + 1)) throw new Error(`bad MCHYPER_PORTS ${process.env.MCHYPER_PORTS}; want lo-hi`);
  for (let p = from; p + 1 <= to; p += 2) {
    if (!(await bindable(p)) || !(await bindable(p + 1))) continue;
    if (reservePort(p)) return p;
  }
  throw new Error(`no free port pair in ${from}-${to}`);
}

const bindable = (port: number) => new Promise<boolean>((res) => {
  const s = createServer();
  s.once("error", () => res(false));
  s.listen({ port, host: "0.0.0.0", exclusive: true }, () => s.close(() => res(true)));
});

/**
 * RCON client. Every request ends: with the answer, or with a RunFailure when the server exits, the connection closes, or
 * the server is idle and silent for `stallS` (under 5% of a core: hung or frozen; a busy command keeps it alive). Before
 * this a request to a frozen server waited forever while its run held the box lease (docs/HISTORY.md Stage 0, SIGSTOP replay).
 */
export class Rcon {
  private sock: any;
  private buf = Buffer.alloc(0);
  private waiters = new Map<number, { res: (s: string | null) => void; rej: (e: Error) => void }>();
  private nextId = 1;
  private constructor(private guard: Child | null, private stallS: number) {}

  static async connect(port: number, password: string, guard: Child | null = null, stallS = 120): Promise<Rcon> {
    const r = new Rcon(guard, stallS);
    await new Promise<void>((res, rej) => {
      r.sock = connect({ host: "127.0.0.1", port }, () => res());
      r.sock.on("error", rej);
      r.sock.on("data", (d: Buffer) => r.onData(d));
      r.sock.on("close", () => r.failAll(new RunFailure(`RCON connection to port ${port} closed${guard?.exit ? `: ${guard.describeExit()}` : ""}`)));
    });
    const ok = await r.request(3, password);
    if (ok === null) throw new Error("rcon auth failed");
    return r;
  }

  private failAll(e: Error) { for (const [k, w] of this.waiters) { this.waiters.delete(k); w.rej(e); } }

  private onData(d: Buffer) {
    this.buf = Buffer.concat([this.buf, d]);
    while (this.buf.length >= 4) {
      const len = this.buf.readInt32LE(0);
      if (this.buf.length < 4 + len) break;
      const id = this.buf.readInt32LE(4);
      const body = this.buf.subarray(12, 4 + len - 2).toString("utf8");
      this.buf = this.buf.subarray(4 + len);
      const w = this.waiters.get(id);
      if (w) { this.waiters.delete(id); w.res(body); }
      else if (id === -1) for (const [k, fn] of this.waiters) { this.waiters.delete(k); fn.res(null); }
    }
  }

  private async request(type: number, body: string): Promise<string | null> {
    const id = this.nextId++;
    const b = Buffer.from(body, "utf8");
    const pkt = Buffer.alloc(14 + b.length);
    pkt.writeInt32LE(10 + b.length, 0); pkt.writeInt32LE(id, 4); pkt.writeInt32LE(type, 8); b.copy(pkt, 12);
    const answer = new Promise<string | null>((res, rej) => { this.waiters.set(id, { res, rej }); this.sock.write(pkt); });
    const g = this.guard;
    if (!g) return answer;
    let idle = 0, last = g.cpuUs();
    for (;;) {
      const r = await Promise.race([answer.then((v) => ({ v })), g.died(), Bun.sleep(1000).then(() => null)]); // watch-run: ok (the answer and the exit are the events; the tick samples CPU for the stall rule)
      if (r) return r.v;
      const cpu = g.cpuUs();
      idle = cpu - last > 50_000 ? 0 : idle + 1;
      last = cpu;
      if (idle >= this.stallS) {
        this.waiters.delete(id);
        throw new RunFailure(`${g.name} stopped answering RCON \`${body.slice(0, 80)}\`: no reply and under 5% of a core for ${this.stallS} s (hung or frozen)\n  log ${g.logPath}`);
      }
    }
  }

  async cmd(c: string): Promise<string> { return (await this.request(2, c)) ?? ""; }
  close() { try { this.sock.destroy(); } catch {} }
}

export interface ServerSpec {
  id: string; // short name for the child and its scope unit
  dir: string; // server working dir (world, logs, properties)
  java: string; // the java binary (or a native server binary such as Calcite's)
  jvmArgs: string[];
  launch: string[]; // e.g. ["-jar", jar, "nogui"] or ["@libraries/.../unix_args.txt", "nogui"]
  port: number;
  rconPort: number;
  properties: Record<string, string | number | boolean>;
  cpuQuotaPct: number;
  memoryMaxMb: number;
  startStallS?: number; // start-up fails when the server neither logs nor uses CPU for this long (default 180)
}

export class Server {
  child: Child | null = null;
  rcon: Rcon | null = null;
  pid = 0;
  onLine: ((line: string) => void) | null = null; // sees every log line as it arrives

  constructor(readonly run: Run, readonly spec: ServerSpec) {}

  get logLines(): string[] { return this.child?.lines ?? []; }
  /** The server's console output, beside the run's own log, so it outlives the server folder (deleted after every run). */
  get logPath() { return join(this.run.dir, `${this.spec.id}.console.log`); }
  get unit() { return this.child?.unit; }
  get exited() { return !!this.child?.exit; }

  async start() {
    const s = this.spec;
    this.run.check(); // after Ctrl-C the run is stopping: never start another server
    mkdirSync(s.dir, { recursive: true });
    await Bun.write(join(s.dir, "eula.txt"), "# accepted for a throwaway local benchmark server\neula=true\n");
    const props = { "server-port": s.port, "server-ip": "127.0.0.1", "online-mode": false, "enable-rcon": true, "rcon.port": s.rconPort, "rcon.password": "mchyper", ...s.properties };
    await Bun.write(join(s.dir, "server.properties"), Object.entries(props).map(([k, v]) => `${k}=${v}`).join("\n") + "\n");
    const child = this.child = this.run.spawn(`server-${s.id}`, [s.java, ...s.jvmArgs, ...s.launch], {
      cwd: s.dir, stdin: "pipe", stopLine: "stop", logFile: this.logPath, quiet: true,
      cpuQuotaPct: s.cpuQuotaPct, memoryMaxMb: s.memoryMaxMb,
    });
    this.run.defer(() => releasePort(s.port));
    let ready = false, failed = "";
    child.onLine = (line) => {
      this.onLine?.(line);
      if (/\bDone \([\d.,]+s\)!/.test(line)) ready = true;
      if (/FAILED TO BIND|Encountered an unexpected exception|Exception in server tick loop|Failed to start the minecraft server/.test(line)) failed ||= line;
    };
    // ready, failed, exited or stalled: progress is CPU or log output; a long but busy start (ATM10: 150-290 s) is fine
    const stallS = s.startStallS ?? 180;
    let lastCpu = child.cpuUs(), lastOut = child.outputCount, idle = 0;
    while (!ready) {
      if (failed) throw new RunFailure(`server failed to start: ${failed.trim()}\n  log ${this.logPath}`);
      if (child.exit) throw new RunFailure(`server exited during start: ${child.describeExit()}`);
      this.run.check();
      await Promise.race([child.exited, Bun.sleep(1000)]); // watch-run: ok (start-up progress sampling; exit is the raced event)
      const cpu = child.cpuUs(), out = child.outputCount;
      idle = cpu - lastCpu > 50_000 || out !== lastOut ? 0 : idle + 1;
      lastCpu = cpu; lastOut = out;
      if (idle >= stallS && !ready) throw new RunFailure(`server stalled during start: no log line and under 5% of a core for ${stallS} s\n  log ${this.logPath}, last lines:\n${child.lines.slice(-6).map((l) => `    ${l}`).join("\n")}`);
    }
    this.pid = child.pid; // systemd-run --scope exec()s, so the spawned pid is the server itself on both paths
    this.rcon = await Rcon.connect(s.rconPort, "mchyper", child);
    return this;
  }

  /** Types lines on the server console, the way an admin does; answers arrive in the log. A whole batch runs in one tick. */
  console(lines: string[]) {
    if (!this.child) throw new Error("server not started");
    this.child.write(lines);
  }

  /** Waits until the log shows a line matching re; fails at once if the server exits. */
  async waitLog(re: RegExp, timeoutMs: number) {
    const child = this.child!;
    const start = child.outputCount;
    const t0 = Date.now();
    for (;;) {
      const fresh = child.outputCount - start;
      for (const l of child.lines.slice(-Math.min(child.lines.length, fresh + 5))) if (re.test(l)) return l;
      if (child.exit) throw new RunFailure(`server exited while waiting for ${re}: ${child.describeExit()}`);
      if (Date.now() - t0 > timeoutMs) throw new RunFailure(`timed out waiting for ${re}`);
      this.run.check();
      await Promise.race([child.exited, Bun.sleep(100)]); // watch-run: ok (log tail check; exit is the raced event)
    }
  }

  /** The one stop sequence (run.ts Child.stop). Idempotent. */
  async stop() {
    this.rcon?.close();
    this.rcon = null;
    if (this.child) await this.child.stop();
    releasePort(this.spec.port);
  }
}
