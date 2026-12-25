// One run lifecycle for every tool (chunks, bench, netbench, density, oracle, join-check), after Calcite's
// tools/bench-common.sh (one scratch folder, `trap EXIT` cleanup and `trap 'exit 1' INT TERM` shared by every bench-*.sh):
//   main(tool, needs, body): preflight (seconds, before the lease or any download) -> body -> finally: stop every child,
//   run cleanups, release locks, write status.json beside run.log, exit with a code that says what happened.
//   run.spawn(): every child in its own process group (and a capped systemd scope when the machine has one), its output
//   in a log file, its CPU and memory readable, and ONE stop sequence on every path: console line -> wait while it
//   still works -> SIGTERM the group -> wait while it still works -> SIGKILL. Waits end on progress stalling (CPU flat
//   and no output), never on a guessed timeout, so a JVM writing its exit-time AOT cache or saving a world is not cut
//   off, and a hung one is not waited on for an hour.
//   An exit is always named: exit code or signal, the cgroup's OOM kills, the JVM's own OutOfMemoryError / hs_err file,
//   and the last lines it printed.
//   Ctrl-C / SIGTERM: the run is marked stopping (run.check() and starting a new child throw), every child is stopped
//   with the same sequence, the body unwinds, status "interrupted", exit 130. A second signal kills the groups at once.
import { appendFileSync, existsSync, mkdirSync, openSync, readFileSync, readdirSync, rmSync, writeSync, closeSync, writeFileSync, watch } from "node:fs";
import { join, dirname } from "node:path";
import { ROOT, RESULTS, machine, preflight, describeMachine, PreflightError, ownCgroup, type Machine, type Needs } from "./machine.ts";
import { acquireBox, acquireServerSlot, releaseAllLocks } from "./lock.ts";

const stamp = () => new Date().toISOString().replace(/[-:]/g, "").replace(/\..*/, "").replace("T", "-");
const hhmmss = () => new Date().toLocaleTimeString("en-US", { hour12: false });

export class Interrupted extends Error { constructor(sig: string) { super(`interrupted by ${sig}`); this.name = "Interrupted"; } }
/** An expected failure with a cause worth one line (no stack trace in the summary). */
export class RunFailure extends Error { constructor(m: string) { super(m); this.name = "RunFailure"; } }

export interface ExitInfo { code: number | null; signal: string | null; oomKills: number; requested: boolean }

export interface SpawnOpts {
  cwd: string;
  cpuQuotaPct?: number; // systemd scope only (the sandbox is the cap elsewhere)
  memoryMaxMb?: number; // systemd scope only
  stdin?: "pipe" | "ignore";
  env?: Record<string, string>;
  logFile?: string; // stdout+stderr land here (default: <run dir>/<name>.log)
  stopLine?: string; // typed on stdin to ask for a clean stop (Minecraft and Calcite: "stop"; the bot swarm: "stop")
  quiet?: boolean; // don't echo the child's output (it is still in its log file and in lines)
  stdout?: boolean; // echo the child's output to this tool's stdout as is (a tool whose output is its result)
  keepLines?: number; // how many output lines to keep in memory (default 5000)
}

const CLK_TCK = 100;
const CG_MARK = "@@mchyper-cgroup ";
const readNum = (f: string) => { try { return Number(readFileSync(f, "utf8").trim()); } catch { return NaN; } };
const read = (f: string) => { try { return readFileSync(f, "utf8"); } catch { return ""; } };

/** A process and all its descendants, from /proc. */
export function procTree(pid: number): number[] {
  const out = [pid];
  let tasks: string[] = [];
  try { tasks = readdirSync(`/proc/${pid}/task`); } catch { return out; }
  for (const t of tasks) for (const c of read(`/proc/${pid}/task/${t}/children`).split(" ").filter(Boolean).map(Number)) out.push(...procTree(c));
  return out;
}

function oomKillsIn(cg: string): number {
  const m = read(`/sys/fs/cgroup${cg}/memory.events`).match(/^oom_kill (\d+)$/m);
  return m ? Number(m[1]) : 0;
}

/** A child's scope goes when the scope this tool runs in goes: a tool killed outright (a shell's time limit) used to leave its server running for good. */
function boundToCaller(): string[] {
  const own = read("/proc/self/cgroup").trim().match(/user@\d+\.service\/.*\/([^/]+\.scope)$/)?.[1];
  return own ? ["-p", `BindsTo=${own}`, "-p", `After=${own}`, "-p", "TimeoutStopSec=10"] : [];
}

export class Child {
  readonly proc: ReturnType<typeof Bun.spawn>;
  readonly pid: number;
  readonly unit?: string; // systemd scope unit, when scoped
  readonly logPath: string;
  cgroup = ""; // the scope's cgroup path, when scoped
  lines: string[] = [];
  outputCount = 0;
  onLine: ((line: string) => void) | null = null;
  exit: ExitInfo | null = null;
  readonly exited: Promise<ExitInfo>;
  private stopRequested = false;
  private oomSeen = 0;
  private parentOom0: number;
  private parentCg: string;
  private pumps: Promise<void>[] = [];
  private oomWatch: ReturnType<typeof watch> | undefined;

  constructor(readonly run: Run, readonly name: string, argv: string[], readonly o: SpawnOpts) {
    const m = run.machine;
    const scoped = m.systemd && (o.cpuQuotaPct || o.memoryMaxMb);
    if (scoped) this.unit = `mchyper-${name}-${run.id}`.replace(/[^A-Za-z0-9:_.\\-]/g, "-");
    const full = scoped
      ? ["systemd-run", "--user", "--scope", "--quiet", `--unit=${this.unit}`, ...boundToCaller(), ...(o.cpuQuotaPct ? ["-p", `CPUQuota=${o.cpuQuotaPct}%`] : []),
        ...(o.memoryMaxMb ? ["-p", `MemoryMax=${o.memoryMaxMb}M`, "-p", "MemorySwapMax=0"] : []),
        // the first line names the scope's cgroup (systemd-run moved the process there before exec), then the command
        // replaces bash with the same pid: an event to read, where asking systemctl right after spawn races registration
        "bash", "-c", `echo "${CG_MARK}$(sed -n 's/^0:://p' /proc/self/cgroup)"; exec "$@"`, "mchyper", ...argv]
      : argv;
    const logFile = o.logFile ?? join(run.dir, `${name}.log`);
    mkdirSync(dirname(logFile), { recursive: true });
    this.logPath = logFile;
    // detached: setsid, so the child leads its own process group (signals reach all of it) and a terminal Ctrl-C reaches
    // only this tool, which then stops children in order instead of the terminal killing them mid-save
    this.proc = Bun.spawn(full, { cwd: o.cwd, stdin: o.stdin ?? "ignore", stdout: "pipe", stderr: "pipe", env: { ...process.env, ...o.env }, detached: true } as any);
    this.pid = this.proc.pid;
    // OOM kills: the scope's own counter while it lives, and the parent cgroup's hierarchical counter as a fallback
    // (the scope's cgroup is gone the moment its last process dies; without systemd the parent is this tool's cgroup)
    this.parentCg = scoped ? "" : ownCgroup();
    this.parentOom0 = this.parentCg ? oomKillsIn(this.parentCg) : 0;
    const fd = openSync(logFile, "a");
    const keep = o.keepLines ?? 5000;
    const pump = async (stream: ReadableStream<Uint8Array>) => {
      const dec = new TextDecoder();
      let carry = "";
      for await (const chunk of stream) {
        const text = dec.decode(chunk, { stream: true });
        writeSync(fd, text);
        const parts = (carry + text).split("\n");
        carry = parts.pop()!;
        for (const line of parts) {
          if (line.startsWith(CG_MARK) && !this.cgroup) { this.onCgroup(line.slice(CG_MARK.length).trim()); continue; }
          this.lines.push(line);
          this.outputCount++;
          if (this.lines.length > keep) this.lines.splice(0, this.lines.length - keep);
          if (o.stdout) process.stdout.write(line + "\n");
          else if (!o.quiet) process.stderr.write(`  ${name}| ${line}\n`);
          this.onLine?.(line);
        }
      }
      if (carry) { this.lines.push(carry); this.outputCount++; this.onLine?.(carry); }
    };
    this.pumps = [pump(this.proc.stdout as ReadableStream<Uint8Array>), pump(this.proc.stderr as ReadableStream<Uint8Array>)];
    this.exited = (async () => {
      await this.proc.exited;
      await Promise.all(this.pumps).catch(() => {});
      closeSync(fd);
      try { this.oomWatch?.close(); } catch {}
      const parentDelta = this.parentCg ? oomKillsIn(this.parentCg) - this.parentOom0 : 0;
      const oom = Math.max(this.oomSeen, this.cgroup ? oomKillsIn(this.cgroup) : 0, this.proc.signalCode === "SIGKILL" && !this.stopRequested ? parentDelta : 0);
      this.exit = { code: this.proc.exitCode, signal: this.proc.signalCode ?? null, oomKills: oom, requested: this.stopRequested };
      run.children.delete(this);
      if (this.unit) Bun.spawnSync(["systemctl", "--user", "reset-failed", `${this.unit}.scope`], { stdout: "ignore", stderr: "ignore" });
      return this.exit;
    })();
    run.children.add(this);
  }

  /** The scope's cgroup is known: watch its memory.events (inotify fires on every change) to read oom_kill before the
   * cgroup vanishes with the scope; the parent's hierarchical counter is the fallback when the event loses that race. */
  private onCgroup(cg: string) {
    this.cgroup = cg;
    this.parentCg = dirname(cg);
    this.parentOom0 = oomKillsIn(this.parentCg);
    try { this.oomWatch = watch(`/sys/fs/cgroup${cg}/memory.events`, () => { this.oomSeen = Math.max(this.oomSeen, oomKillsIn(cg)); }); } catch {}
  }

  /** Types lines on the child's stdin (its console). */
  write(lines: string[]) {
    const stdin = this.proc.stdin as import("bun").FileSink | undefined;
    if (!stdin || typeof stdin === "number") throw new Error(`${this.name} was started without stdin: "pipe"`);
    stdin.write(lines.join("\n") + "\n");
    stdin.flush();
  }

  /** Every pid of the child: its scope's cgroup when scoped, else its process tree. */
  pids(): number[] {
    if (this.exit) return [];
    if (this.cgroup) { const p = read(`/sys/fs/cgroup${this.cgroup}/cgroup.procs`).split("\n").filter(Boolean).map(Number); if (p.length) return p; }
    return procTree(this.pid);
  }

  /** CPU time of the whole child in microseconds (cgroup cpu.stat, else utime+stime over its process tree). */
  cpuUs(): number {
    if (this.cgroup) { const m = read(`/sys/fs/cgroup${this.cgroup}/cpu.stat`).match(/usage_usec (\d+)/); if (m) return Number(m[1]); }
    let ticks = 0;
    for (const p of procTree(this.pid)) { const st = read(`/proc/${p}/stat`); if (st) { const f = st.slice(st.lastIndexOf(")") + 2).split(" "); ticks += Number(f[11]) + Number(f[12]); } }
    return (ticks / CLK_TCK) * 1e6;
  }

  /** Resident memory now, bytes (cgroup memory.current, else VmRSS over the tree). */
  memBytes(): number {
    if (this.cgroup) { const v = readNum(`/sys/fs/cgroup${this.cgroup}/memory.current`); if (Number.isFinite(v)) return v; }
    let kb = 0;
    for (const p of procTree(this.pid)) kb += Number(read(`/proc/${p}/status`).match(/VmRSS:\s+(\d+)/)?.[1] ?? 0);
    return kb * 1024;
  }

  /** Peak memory so far in MB (cgroup memory.peak, else the sum of VmHWM over the tree). */
  memPeakMb(): number {
    if (this.cgroup) for (const f of ["memory.peak", "memory.current"]) { const v = readNum(`/sys/fs/cgroup${this.cgroup}/${f}`); if (Number.isFinite(v)) return Math.round(v / 1e6); }
    let kb = 0;
    for (const p of procTree(this.pid)) kb += Number(read(`/proc/${p}/status`).match(/VmHWM:\s+(\d+)/)?.[1] ?? 0);
    return Math.round((kb * 1024) / 1e6);
  }

  private signal(sig: "SIGTERM" | "SIGKILL") {
    try { process.kill(-this.pid, sig); } catch {}
    if (this.unit) Bun.spawnSync(["systemctl", "--user", "kill", `--signal=${sig}`, `${this.unit}.scope`], { stdout: "ignore", stderr: "ignore" });
  }

  /** Bytes the child's process tree has written through write syscalls (files, pipes, sockets; /proc/<pid>/io wchar). */
  writtenBytes(): number {
    let n = 0;
    for (const p of procTree(this.pid)) n += Number(read(`/proc/${p}/io`).match(/wchar:\s+(\d+)/)?.[1] ?? 0);
    return n;
  }

  /** Waits for the child to exit; gives up when it stops making progress for `stallS` seconds in a row, or spins (CPU
   * busy, nothing printed or written) for `spinS` seconds in a row. Progress, not a guessed deadline: a JVM saving a
   * world or dumping a cache at exit writes, so the wait goes on; ATM10's server thread spinning in
   * ChunkMap.processUnloads after `stop` (100% CPU, nothing written, never exits) does not. */
  async waitExit(stallS: number, spinS = 120, progress = true): Promise<{ exited: boolean; why: string }> {
    let lastCpu = this.cpuUs(), lastOut = this.outputCount, lastW = this.writtenBytes(), idleS = 0, spinningS = 0;
    while (!this.exit) {
      const done = await Promise.race([this.exited.then(() => true), Bun.sleep(1000).then(() => false)]); // watch-run: ok (progress sampling; exit itself is the event raced here)
      if (done) return { exited: true, why: "" };
      // A child with no work to finish at exit (the bot swarm): its packets and log lines are not progress toward exiting.
      if (!progress) { if (++idleS >= stallS) return { exited: false, why: `no exit in ${stallS} s` }; continue; }
      const cpu = this.cpuUs(), out = this.outputCount, w = this.writtenBytes();
      const wrote = out !== lastOut || w !== lastW;
      const cpuBusy = cpu - lastCpu > 50_000 || !Number.isFinite(cpu);
      lastCpu = cpu; lastOut = out; lastW = w;
      idleS = wrote || cpuBusy ? 0 : idleS + 1;
      spinningS = wrote ? 0 : cpuBusy ? spinningS + 1 : 0;
      if (idleS >= stallS) return { exited: false, why: `no exit and no progress ${stallS} s` };
      if (spinningS >= spinS) return { exited: false, why: `spinning (CPU busy ${spinS} s, nothing printed or written)` };
    }
    return { exited: true, why: "" };
  }

  /** The one stop sequence: console stop line -> wait while working -> SIGTERM the group -> wait while working -> SIGKILL. */
  /** `progress: false` for a child with nothing to finish at exit: it gets `stallS` seconds per step, however busy. */
  async stop(o: { stallS?: number; spinS?: number; progress?: boolean } = {}): Promise<ExitInfo> {
    if (this.exit) return this.exit;
    const stallS = o.stallS ?? 30, spinS = o.spinS ?? 120, progress = o.progress ?? true;
    this.stopRequested = true;
    if (this.o.stopLine && this.o.stdin === "pipe") {
      try { this.write([this.o.stopLine]); } catch {}
      const w = await this.waitExit(stallS, spinS, progress);
      if (w.exited) return this.exit!;
      this.run.log(`${this.name}: ${w.why} after "${this.o.stopLine}"; sending SIGTERM`);
    }
    this.signal("SIGTERM");
    const w = await this.waitExit(stallS, spinS, progress);
    if (w.exited) return this.exit!;
    this.run.log(`${this.name}: ${w.why} after SIGTERM; sending SIGKILL`);
    this.signal("SIGKILL");
    await Promise.race([this.exited, Bun.sleep(10_000)]); // watch-run: ok (bounded wait for the kernel to reap after SIGKILL)
    if (this.unit) Bun.spawnSync(["systemctl", "--user", "stop", `${this.unit}.scope`], { stdout: "ignore", stderr: "ignore" });
    return this.exit ?? { code: null, signal: "SIGKILL", oomKills: 0, requested: true };
  }

  /** Why it exited, in one paragraph: code or signal, OOM kills, the JVM's own crash notes, its last output lines. */
  describeExit(): string {
    const e = this.exit;
    if (!e) return `${this.name} is still running`;
    const parts = [e.signal ? `killed by ${e.signal}` : `exit code ${e.code}`];
    if (e.oomKills > 0) parts.push(`the kernel OOM killer killed it (oom_kill ${e.oomKills}${this.o.memoryMaxMb ? `, MemoryMax ${this.o.memoryMaxMb} MB` : ""})`);
    else if (e.signal === "SIGKILL" && !e.requested) parts.push(`nothing in this tool sent SIGKILL: another process did (kill -9, a supervisor) or the kernel ran the whole machine (${machine().memGb} GB) out of memory${this.cgroup ? "; its own cgroup counted no OOM kill" : ""}`);
    const oomLine = this.lines.find((l) => /java\.lang\.OutOfMemoryError/.test(l));
    if (oomLine) parts.push(`the JVM ran out of heap: ${oomLine.trim().slice(0, 160)}`);
    const errLine = this.lines.find((l) => /UnsupportedClassVersionError|Could not find or load main class|Error occurred during initialization of VM|Invalid maximum heap size|Address already in use|FAILED TO BIND/.test(l));
    if (errLine) parts.push(errLine.trim().slice(0, 200));
    try { const hs = readdirSync(this.o.cwd).find((f) => /^hs_err_pid\d+\.log$/.test(f)); if (hs) parts.push(`JVM crash log ${join(this.o.cwd, hs)}`); } catch {}
    const tail = this.lines.filter((l) => l.trim()).slice(-8).map((l) => `    ${l.slice(0, 240)}`).join("\n");
    return `${this.name} ${parts.join("; ")}\n  log ${this.logPath}${tail ? `, last lines:\n${tail}` : " (it printed nothing)"}`;
  }

  /** Rejects with the child's exit description as soon as it exits; races any wait that needs it alive. */
  died(): Promise<never> {
    return this.exited.then(() => { throw new RunFailure(`${this.name} exited: ${this.describeExit()}`); });
  }
}

export class Run {
  readonly id: string;
  readonly dir: string;
  readonly logPath: string;
  machine!: Machine;
  stopping: string | null = null;
  /** Rejects once a signal has stopped every child: main() then finishes the run even if the body awaits something
   * nothing will ever settle (an unguarded wait on a server that is gone; docs/HISTORY.md Stage 0 "lock held through a hang"). */
  readonly interrupted: Promise<never>;
  interrupt!: (e: Error) => void;
  status: "ok" | "failed" | "interrupted" | "preflight" = "ok";
  cause = "";
  readonly children = new Set<Child>();
  private cleanups: (() => unknown)[] = [];
  private t0 = Date.now();

  constructor(readonly tool: string) {
    this.interrupted = new Promise<never>((_, rej) => { this.interrupt = rej; });
    this.interrupted.catch(() => {}); // handled by main()'s race; no unhandled rejection when the body already finished
    this.id = `${stamp()}-${Math.random().toString(36).slice(2, 6)}`;
    this.dir = join(ROOT, ".runs", "logs", `${tool.replace(/[^A-Za-z0-9_.-]/g, "-")}-${this.id}`);
    mkdirSync(this.dir, { recursive: true });
    this.logPath = join(this.dir, "run.log");
  }

  log = (m: string) => {
    const line = `[${this.tool} ${hhmmss()}] ${m}`;
    process.stderr.write(line + "\n");
    try { appendFileSync(this.logPath, line + "\n"); } catch {}
  };

  /** Throws when the run is being stopped (Ctrl-C/SIGTERM): call between steps so nothing new starts. */
  check() { if (this.stopping) throw new Interrupted(this.stopping); }

  /** Registers a cleanup (LIFO, run in `finally` and on signals). Returns its remover. */
  defer(fn: () => unknown): () => void {
    this.cleanups.push(fn);
    return () => { const i = this.cleanups.indexOf(fn); if (i >= 0) this.cleanups.splice(i, 1); };
  }

  spawn(name: string, argv: string[], o: SpawnOpts): Child {
    this.check();
    return new Child(this, name, argv, o);
  }

  /** The box lease: one measured run on a shared box at a time. Taken after preflight and preparation (downloads,
   * installs, builds never hold it), released when the run ends. Every run first takes the server slot (one game JVM
   * per host, lock.ts); `wait: false` (--no-wait) then skips only the measured-run lease and the quiet-CPU wait.
   * `slot: false` is for runs that start no game JVM (netbench's native loops). */
  async lease(o: { wait?: boolean; quiet?: boolean; slot?: boolean } = {}) {
    const note = `${this.tool} ${process.argv.slice(2).join(" ")}`.slice(0, 160);
    if (o.slot !== false) await acquireServerSlot(this.log, note, () => this.check());
    if (o.wait === false) return;
    await acquireBox(this.log, note, () => this.check());
    if (o.quiet !== false) await waitForQuietBox(this);
  }

  /** Appends one JSONL row to results/<file>, stamped with the run's status, machine and job, so busy-box or failed
   * rows stay filterable instead of being thrown away. */
  row(file: string, data: Record<string, unknown>) {
    const m = machine();
    const r = { at: new Date().toISOString(), ...data, run: this.id, machine: { id: m.id, cpu: m.cpu, cores: m.cores, memGb: m.memGb, kernel: m.kernel, systemd: m.systemd, container: m.container, load1: m.load1 }, job: m.job, git: gitHead(), log: this.logPath };
    mkdirSync(RESULTS, { recursive: true });
    appendFileSync(join(RESULTS, file), JSON.stringify(r) + "\n");
    return r;
  }

  /** Stops every child (one sequence each, in parallel), then runs cleanups LIFO, then releases every lock. */
  async close() {
    await Promise.all([...this.children].map((c) => c.stop().catch((e) => this.log(`stopping ${c.name}: ${e}`))));
    for (const fn of this.cleanups.splice(0).reverse()) { try { await fn(); } catch (e) { this.log(`cleanup: ${e}`); } }
    releaseAllLocks();
  }

  elapsedS() { return +((Date.now() - this.t0) / 1000).toFixed(1); }
}

let gitCached: string | undefined;
export function gitHead(): string {
  if (gitCached !== undefined) return gitCached;
  try {
    const r = Bun.spawnSync(["git", "-C", ROOT, "rev-parse", "--short", "HEAD"], { stdout: "pipe", stderr: "ignore" });
    const dirty = Bun.spawnSync(["git", "-C", ROOT, "status", "--porcelain", "--", "tools", "native", "agent"], { stdout: "pipe", stderr: "ignore" }).stdout.toString().trim();
    gitCached = r.exitCode === 0 ? r.stdout.toString().trim() + (dirty ? "+dirty" : "") : "";
  } catch { gitCached = ""; }
  gitCached ||= process.env.GITHUB_SHA?.slice(0, 7) ?? ""; // a CI checkout without git (actions/checkout's API download)
  return gitCached;
}

/** First line of an error, for a status cause. */
export const causeOf = (e: unknown) => (e instanceof Error ? e.message : String(e)).split("\n")[0].slice(0, 200);

/** Waits while another Minecraft server JVM runs (another worker's, not ours) and while the box is busy, holding the
 * lease so nothing else starts meanwhile. Reads /proc, not pgrep: a bare container has no procps. */
async function waitForQuietBox(run: Run) {
  const mine = new Set([...run.children].flatMap((c) => c.pids()));
  const others = () => {
    const out: string[] = [];
    for (const p of readdirSync("/proc").filter((d) => /^\d+$/.test(d)).map(Number)) {
      if (mine.has(p) || p === process.pid) continue;
      const cmd = read(`/proc/${p}/cmdline`).split("\0");
      if (/(^|\/)java$/.test(cmd[0] ?? "") && cmd.includes("nogui")) out.push(`${p} ${cmd.join(" ").slice(0, 160)}`);
    }
    return out;
  };
  const watchStart = Date.now();
  for (let i = 0; ; i++) {
    run.check();
    const o = others();
    if (!o.length) break;
    if (i === 0) run.log(`waiting for other Minecraft server JVMs to finish:\n  ${o.join("\n  ")}`);
    if (Date.now() - watchStart > 60 * 60_000) throw new RunFailure("other server JVMs still running after 60 min; rerun with --no-wait to stack anyway");
    await Bun.sleep(10_000); // watch-run: ok (another tool's JVM has no event we can subscribe to)
  }
  // the live ARK servers alone use ~1.5 cores on the build host: wait while everything else uses more than maxBusyCores
  const maxBusyCores = Number(process.env.MCHYPER_MAX_BUSY ?? 2.5);
  const box = () => { const p = read("/proc/stat").split("\n")[0].trim().split(/\s+/).slice(1).map(Number); const idle = p[3] + p[4]; const total = p.reduce((a, b) => a + b, 0); return { busy: total - idle, total }; };
  for (let i = 0; ; i++) {
    run.check();
    const a0 = box();
    await Bun.sleep(5000); // watch-run: ok (a 5 s CPU sample of the whole box)
    const a1 = box();
    const cores = ((a1.busy - a0.busy) / Math.max(1, a1.total - a0.total)) * machine().cores;
    if (cores <= maxBusyCores) { if (i) run.log(`box calm (${cores.toFixed(1)} cores busy)`); return; }
    if (i === 0) run.log(`box busy (${cores.toFixed(1)} cores > ${maxBusyCores}); waiting for it to calm down`);
    if (i > 240) { run.log(`box still busy after 20 min (${cores.toFixed(1)} cores); running anyway, the rows record the load`); return; }
  }
}

let installed: Run | null = null;
function installSignals(run: Run) {
  installed = run;
  for (const sig of ["SIGINT", "SIGTERM", "SIGHUP"] as const)
    process.on(sig, () => {
      const r = installed!;
      if (r.stopping) {
        r.log(`${sig} again: killing every child now`);
        for (const c of r.children) { try { process.kill(-c.pid, "SIGKILL"); } catch {} }
        releaseAllLocks();
        process.exit(130);
      }
      r.stopping = sig;
      r.log(`${sig}: stopping everything this run started (again to kill at once)`);
      // stop children now; the body fails out of whatever it awaits (died()), and main()'s finally writes the status.
      // One event-loop turn after the last child stopped, main() stops waiting for a body that did not.
      Promise.all([...r.children].map((c) => c.stop().catch(() => {}))).then(() => setImmediate(() => r.interrupt(new Interrupted(sig))));
    });
}

/** Runs one tool invocation: preflight, body, and the one `finally` every tool shares. Exit codes: 0 ok, 1 failed,
 * 2 preflight (nothing started), 130 interrupted. The body may return its own exit code (e.g. 1 for "DIFFERENT"). */
export async function main(tool: string, needs: Needs | ((run: Run) => Needs | Promise<Needs>), body: (run: Run) => Promise<number | void>): Promise<never> {
  const run = new Run(tool);
  installSignals(run);
  let code = 0;
  try {
    run.machine = machine();
    // a tool working out its needs (parsing its arguments, reading pins) fails as preflight: exit 2, cause, no stack
    const n = typeof needs === "function" ? await Promise.resolve().then(() => needs(run)).catch((e) => { throw e instanceof PreflightError ? e : new PreflightError(tool, [(e as Error).message]); }) : needs;
    run.machine = await preflight(tool, n);
    // tools/job.ts asks every step before running any: preflight only, then nothing (no run folder left behind)
    if (process.env.MCHYPER_PREFLIGHT_ONLY) { rmSync(run.dir, { recursive: true, force: true }); process.exit(0); }
    run.log(`machine ${describeMachine(run.machine)}`);
    run.log(`log ${run.logPath}`);
    const r = await Promise.race([body(run), run.interrupted]);
    code = typeof r === "number" ? r : 0;
    if (code !== 0) { run.status = "failed"; run.cause ||= `exit ${code}`; }
  } catch (e) {
    if (run.stopping) { run.status = "interrupted"; run.cause = `interrupted by ${run.stopping}`; code = 130; }
    else if (e instanceof PreflightError) {
      run.status = "preflight"; run.cause = e.problems.join("; "); code = 2;
      if (process.env.MCHYPER_PREFLIGHT_ONLY) console.log(`@@mchyper-preflight ${JSON.stringify({ missing: e.missing, other: e.problems.length - e.missing.length })}`);
    }
    else { run.status = "failed"; run.cause = causeOf(e); code = 1; }
    const text = e instanceof PreflightError || e instanceof RunFailure || e instanceof Interrupted ? (e as Error).message : (e as Error)?.stack ?? String(e);
    run.log(run.status === "preflight" ? text : run.status === "interrupted" ? `${run.cause}; the body was at: ${text.split("\n")[0]}` : `FAILED: ${text}`);
  } finally {
    await run.close();
    const status = { tool, run: run.id, status: run.status, cause: run.cause || undefined, code, seconds: run.elapsedS(), argv: process.argv.slice(2), machine: run.machine ?? machine(), git: gitHead(), log: run.logPath, at: new Date().toISOString() };
    if (process.env.MCHYPER_PREFLIGHT_ONLY) rmSync(run.dir, { recursive: true, force: true });
    else try { writeFileSync(join(run.dir, "status.json"), JSON.stringify(status, null, 1) + "\n"); appendFileSync(join(ROOT, ".runs", "runs.jsonl"), JSON.stringify(status) + "\n"); } catch {}
    run.log(`${run.status}${run.cause ? ` (${run.cause.slice(0, 160)})` : ""} in ${run.elapsedS()} s${process.env.MCHYPER_PREFLIGHT_ONLY ? "" : `; log ${run.logPath}`}`);
  }
  process.exit(code);
}

