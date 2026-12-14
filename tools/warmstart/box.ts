// One Minecraft server in a privileged container (tools/warmstart/Dockerfile: CRIU from a pinned commit), booted from its
// pack or restored from a checkpoint, driven the way tools/lib/server.ts drives a local one: console lines in, log lines
// out, CPU and memory from the container's own cgroup, one stop sequence on every path. Only the mc-hyper checkout is
// mounted (at the same path inside, so every path means the same on both sides) and no port is published: tools reach
// the server at the container's bridge address. The layout inside is entry.sh's.
import { existsSync, mkdirSync, openSync, readFileSync, readSync, closeSync, writeSync, statSync, watch } from "node:fs";
import { join } from "node:path";
import { ROOT } from "../lib/fetch.ts";
import { exec } from "../lib/proc.ts";
import { RunFailure, type Run } from "../lib/run.ts";

export const IMAGE = "mchyper-warmstart:criu-4.3";
const DOCKERFILE_DIR = join(ROOT, "tools", "warmstart");
const read = (f: string) => { try { return readFileSync(f, "utf8"); } catch { return ""; } };

/** Builds the container image once (about a minute: CRIU from source); a no-op when it exists. */
export async function ensureImage(log: (m: string) => void) {
  const has = Bun.spawnSync(["docker", "image", "inspect", IMAGE], { stdout: "ignore", stderr: "ignore" }).exitCode === 0;
  if (has) return;
  log(`building ${IMAGE} (CRIU from source, ~1 min)`);
  await exec(["docker", "build", "-q", "-t", IMAGE, DOCKERFILE_DIR]);
}

/** Removes paths that root wrote inside a container (CRIU images, overlay work dirs) without sudo on the host. */
export async function rootRm(paths: string[]) {
  const ps = paths.filter(existsSync);
  if (!ps.length) return;
  await exec(["docker", "run", "--rm", "-v", `${ROOT}:${ROOT}`, IMAGE, "rm", "-rf", ...ps]);
}

/** Hands root-written files (a CRIU image) to the tool's own user, so the host can read, copy and delete them. */
export async function rootChown(paths: string[]) {
  const uid = process.getuid!(), gid = process.getgid!();
  await exec(["docker", "run", "--rm", "-v", `${ROOT}:${ROOT}`, IMAGE, "chown", "-R", `${uid}:${gid}`, ...paths.filter(existsSync)]);
}

export interface BoxSpec {
  id: string;
  mode: "boot" | "restore" | "restore-lazy"; // restore-lazy: memory paged in on demand (entry.sh)
  ctl: string; // host dir with console.in (FIFO) and console.log
  lowers: string[]; // overlay lower dirs, top first
  upper: string;
  work: string;
  argv?: string[]; // boot: the java command line, run in /mc
  image?: string; // restore: the CRIU image dir
  memoryMb: number;
}

export class Box {
  containerId = "";
  name: string;
  ip = "";
  cgroup = "";
  lines: string[] = [];
  outputCount = 0;
  onLine: ((line: string) => void) | null = null;
  exit: { code: number } | null = null;
  exited!: Promise<{ code: number }>;
  startedAt = 0; // performance.now() when `docker run` was issued
  runS = 0; // seconds `docker run -d` took (container created, entry started)
  private logOff = 0;
  private carry = "";
  private watcher: ReturnType<typeof watch> | undefined;
  private timer: ReturnType<typeof setInterval> | undefined;
  private removeDefer: (() => void) | undefined;

  constructor(readonly run: Run, readonly spec: BoxSpec) { this.name = `mchyper-ws-${spec.id}`; }

  /** waitLoaded (tools/lib/world.ts) reads `s.child`; the box is its own child. */
  get child() { return this; }
  get logPath() { return join(this.spec.ctl, "console.log"); }

  async start() {
    const s = this.spec;
    this.run.check();
    const fifo = join(s.ctl, "console.in");
    mkdirSync(s.ctl, { recursive: true });
    mkdirSync(s.upper, { recursive: true });
    mkdirSync(s.work, { recursive: true });
    if (!existsSync(fifo)) await exec(["mkfifo", fifo]);
    if (!existsSync(this.logPath)) await Bun.write(this.logPath, "");
    this.logOff = statSync(this.logPath).size; // a restore continues an existing console.log: only new lines are this run's
    const entry = join(ROOT, "tools", "warmstart", "entry.sh");
    const tail = s.mode === "boot" ? [String(process.getuid!()), String(process.getgid!()), "--", ...s.argv!] : [s.image!];
    // --hostname fixed: the JVM reads its host name at start, and a restored one must find the same name
    const argv = ["docker", "run", "-d", "--name", this.name, "--privileged", "--hostname", "mchyper-ws", "--label", `mchyper.run=${this.run.id}`,
      "-v", `${ROOT}:${ROOT}`, "-w", ROOT, `--memory=${s.memoryMb}m`, `--memory-swap=${s.memoryMb}m`,
      IMAGE, "bash", entry, s.mode, s.ctl, s.lowers.join(":"), s.upper, s.work, ...tail];
    this.removeDefer = this.run.defer(() => this.stop()); // Ctrl-C and failures stop it the one way: console stop, then docker
    this.startedAt = performance.now();
    this.containerId = (await exec(argv)).trim();
    this.runS = (performance.now() - this.startedAt) / 1000;
    const waiter = Bun.spawn(["docker", "wait", this.containerId], { stdout: "pipe", stderr: "ignore" });
    this.exited = new Response(waiter.stdout).text().then((t) => { this.exit = { code: Number(t.trim()) }; this.pump(); return this.exit; });
    const info = JSON.parse(await exec(["docker", "inspect", this.containerId]))[0];
    this.ip = info.NetworkSettings?.IPAddress || Object.values<any>(info.NetworkSettings?.Networks ?? {})[0]?.IPAddress || "";
    const pid = info.State?.Pid;
    this.cgroup = pid ? join("/sys/fs/cgroup", read(`/proc/${pid}/cgroup`).match(/^0::(.*)$/m)?.[1]?.trim() ?? "") : "";
    this.watcher = watch(s.ctl, () => this.pump());
    this.timer = setInterval(() => this.pump(), 250); // watch-run: ok (a backstop for a missed inotify event on the log)
    this.pump();
    return this;
  }

  private pump() {
    let fd: number;
    try { fd = openSync(this.logPath, "r"); } catch { return; }
    try {
      const buf = Buffer.alloc(1 << 16);
      for (;;) {
        const n = readSync(fd, buf, 0, buf.length, this.logOff);
        if (n <= 0) break;
        this.logOff += n;
        const parts = (this.carry + buf.subarray(0, n).toString("utf8")).split("\n");
        this.carry = parts.pop()!;
        for (const line of parts) {
          this.lines.push(line);
          this.outputCount++;
          if (this.lines.length > 5000) this.lines.splice(0, this.lines.length - 5000);
          this.onLine?.(line);
        }
      }
    } finally { closeSync(fd); }
  }

  /** Types lines on the server console (one write: a batch runs in one tick, as on tools/lib/server.ts). */
  console(lines: string[]) {
    const fd = openSync(join(this.spec.ctl, "console.in"), "r+"); // O_RDWR: a FIFO open that never blocks
    try { writeSync(fd, lines.map((l) => l + "\n").join("")); } finally { closeSync(fd); }
  }

  /** The container's CPU time (every process in it: the server, and criu while it restores). */
  cpuUs(): number { const m = read(join(this.cgroup, "cpu.stat")).match(/^usage_usec (\d+)/m); return m ? Number(m[1]) : 0; }
  memPeakMb(): number { const v = Number(read(join(this.cgroup, "memory.peak")).trim()); return v ? Math.round(v / 1048576) : 0; }
  /** Anonymous memory of the container (the JVM's heap, code and stacks; no page cache). */
  anonMb(): number { const m = read(join(this.cgroup, "memory.stat")).match(/^anon (\d+)/m); return m ? Math.round(Number(m[1]) / 1048576) : 0; }
  memCurrentMb(): number { const v = Number(read(join(this.cgroup, "memory.current")).trim()); return v ? Math.round(v / 1048576) : 0; }

  /** The server JVM's pid on the host and inside the container (NSpid), from the container's cgroup. */
  serverPid(): { host: number; inner: number } | null {
    for (const p of read(join(this.cgroup, "cgroup.procs")).split("\n").filter(Boolean).map(Number)) {
      if (read(`/proc/${p}/comm`).trim() !== "java") continue;
      const ns = read(`/proc/${p}/status`).match(/^NSpid:\s+(.*)$/m)?.[1]?.trim().split(/\s+/).map(Number) ?? [p];
      return { host: p, inner: ns.at(-1)! };
    }
    return null;
  }
  rssMb(): number { const p = this.serverPid(); const kb = p ? Number(read(`/proc/${p.host}/status`).match(/^VmRSS:\s+(\d+)/m)?.[1] ?? 0) : 0; return Math.round(kb / 1024); }

  died(): Promise<never> {
    return this.exited.then((e) => { throw new RunFailure(`${this.name} exited (code ${e.code}); console ${this.logPath}\n${this.lines.slice(-6).map((l) => `    ${l}`).join("\n")}`); });
  }

  /** Waits for a console line matching re among lines that arrive after `fromCount` (default: now). */
  async waitLog(re: RegExp, o: { stallS?: number; fromCount?: number } = {}) {
    const from = o.fromCount ?? this.outputCount;
    const stallS = o.stallS ?? 180;
    let lastCpu = this.cpuUs(), lastOut = this.outputCount, idle = 0;
    for (;;) {
      const fresh = this.outputCount - from;
      for (const l of this.lines.slice(-Math.min(this.lines.length, fresh))) if (re.test(l)) return l;
      if (this.exit) await this.died();
      this.run.check();
      await Promise.race([this.exited, Bun.sleep(250)]); // watch-run: ok (the log tail is pumped by inotify; this samples progress)
      const cpu = this.cpuUs();
      idle = cpu - lastCpu > 12_500 || this.outputCount !== lastOut ? 0 : idle + 0.25;
      lastCpu = cpu; lastOut = this.outputCount;
      if (idle >= stallS) throw new RunFailure(`${this.name}: no ${re} and no log line or CPU for ${stallS} s; console ${this.logPath}`);
    }
  }

  /** Runs CRIU's dump on the server JVM. By default the dump ends the server (the image is the server); with
   * `leaveRunning` the server goes on after it, and hook.sh copies its files into `leaveRunning.dest` while it is still
   * frozen. Returns the dump's wall seconds. */
  async dump(imageDir: string, o: { leaveRunning?: { upper: string; ctl: string; dest: string } } = {}) {
    const p = this.serverPid();
    if (!p) throw new RunFailure(`${this.name}: no server JVM to checkpoint`);
    mkdirSync(imageDir, { recursive: true });
    const lr = o.leaveRunning;
    const env = lr ? ["-e", `WS_UPPER=${lr.upper}`, "-e", `WS_CTL=${lr.ctl}`, "-e", `WS_DEST=${lr.dest}`] : [];
    const extra = lr ? ["--leave-running", "--action-script", join(ROOT, "tools", "warmstart", "hook.sh")] : [];
    const t0 = performance.now();
    const proc = Bun.spawn(["docker", "exec", ...env, this.containerId, "criu", "dump", "-t", String(p.inner), "-D", imageDir,
      "--file-locks", "--tcp-close", "--ghost-limit", "1G", "-v2", "-o", "dump.log", ...extra], { stdout: "pipe", stderr: "pipe" });
    const code = await proc.exited;
    const s = (performance.now() - t0) / 1000;
    if (code !== 0) {
      await rootChown([imageDir]).catch(() => {});
      const why = read(join(imageDir, "dump.log")).split("\n").filter((l) => /Error|Warn/.test(l)).slice(-12).join("\n    ");
      throw new RunFailure(`criu dump failed (exit ${code}):\n    ${why}\n  log ${join(imageDir, "dump.log")}`);
    }
    if (!lr) await this.exited;
    return s;
  }

  /** The one stop sequence: console `stop`, wait while the server saves (CPU or log progress), then docker stop, then kill. */
  async stop() {
    if (!this.containerId) return;
    if (!this.exit) {
      try { this.console(["stop"]); } catch {}
      let lastCpu = this.cpuUs(), lastOut = this.outputCount, idle = 0;
      while (!this.exit && idle < 30) {
        await Promise.race([this.exited, Bun.sleep(1000)]); // watch-run: ok (exit is the raced event; the tick samples save progress)
        const cpu = this.cpuUs();
        idle = cpu - lastCpu > 50_000 || this.outputCount !== lastOut ? 0 : idle + 1;
        lastCpu = cpu; lastOut = this.outputCount;
      }
      if (!this.exit) await exec(["docker", "stop", "-t", "60", this.containerId], { allowFail: true });
    }
    await this.remove();
  }

  async remove() {
    this.watcher?.close();
    if (this.timer) clearInterval(this.timer);
    this.pump();
    if (this.containerId) await exec(["docker", "rm", "-f", this.containerId], { allowFail: true });
    this.removeDefer?.();
  }
}
