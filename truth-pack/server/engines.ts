// Runs a server and measures from outside whose code its processor time went to, so the number is not the server's word.
//   bun truth-pack/server/engines.ts <out.json> <server> <arguments…>
// While it replays, every running thread is stopped 200 times a second and its stack read. Compiled Java (Mojang's classes,
// the mods and Java's own library) runs from memory that belongs to no file; the Blood engine runs from the server's binary.
// Anything called while Java code or the Blood JVM is on the stack counts as the pack's side, not as the engine's.
import { dlopen, FFIType, ptr } from "bun:ffi";
import { spawn, spawnSync } from "node:child_process";
import { closeSync, openSync, readFileSync, readdirSync, readSync, writeFileSync } from "node:fs";

/** Samples while the recording was played: in compiled Java itself, in the Blood JVM or anything else called on Java's behalf, and in the Blood server alone. */
export type Engines = { java: number; vm: number; server: number };

const [SEIZE, INTERRUPT, GETREGS, CONT] = [0x4206, 0x4207, 12, 7], [NOHANG, ALL] = [1, 0x40000000];
const EVERY_MS = 5, STACK = 256 * 1024;

if (import.meta.main) {
  const [report, server, ...args] = process.argv.slice(2);
  const c = dlopen("libc.so.6", {
    ptrace: { args: [FFIType.i64, FFIType.i32, FFIType.u64, FFIType.u64], returns: FFIType.i64 },
    waitpid: { args: [FFIType.i32, FFIType.ptr, FFIType.i32], returns: FFIType.i32 },
  }).symbols;
  // Where the Blood JVM's functions are in the binary.
  const symbols = spawnSync("nm", ["-n", server], { encoding: "utf8", maxBuffer: 1 << 28 }).stdout.split("\n").map((l) => l.split(" ")).filter((l) => /^t$/i.test(l[1] ?? "")).map(([at, , name]) => ({ at: parseInt(at, 16), vm: /^blood\$jvm_/.test(name) }));
  if (!symbols.some((s) => s.vm)) throw new Error("the server's binary does not say which functions are the Blood JVM's");
  const inVm = (offset: number) => {
    let lo = 0, hi = symbols.length;
    while (hi - lo > 1) { const mid = (lo + hi) >> 1; if (symbols[mid].at <= offset) lo = mid; else hi = mid; }
    return symbols[lo].at <= offset && symbols[lo].vm;
  };

  const child = spawn(server, args, { stdio: ["ignore", "inherit", "pipe"] }), pid = child.pid!;
  let playing = false, ended: number | null = null;
  child.stderr.on("data", (d: Buffer) => { process.stderr.write(d); if (d.includes("mchyper-blood: the replay begins")) playing = true; });
  child.on("exit", (code) => (ended ??= code ?? 1));
  for (const s of ["SIGTERM", "SIGINT"] as const) process.on(s, () => { child.kill("SIGKILL"); process.exit(1); });
  process.on("exit", () => child.kill("SIGKILL"));

  const counts: Engines = { java: 0, vm: 0, server: 0 }, seized = new Set<number>();
  const status = new Int32Array(1), regs = new BigUint64Array(27), stack = Buffer.alloc(STACK);
  let memory = -1, code: { from: number; to: number; kind: "java" | "server" | "library"; base: number }[] = [];
  const readMaps = () => {
    const all = readFileSync(`/proc/${pid}/maps`, "utf8").split("\n").map((l) => l.match(/^(\w+)-(\w+) (\S+) (\w+) \S+ (\d+)\s*(.*)$/)).filter((m) => m !== null);
    const base = Math.min(...all.filter((m) => m[6] === server).map((m) => parseInt(m[1], 16)));
    code = all.filter((m) => m[3][2] === "x").map((m) => ({ from: parseInt(m[1], 16), to: parseInt(m[2], 16), kind: m[6] === server ? "server" : m[6] === "" || m[6].includes("/images/") ? "java" : "library", base }));
  };
  const whose = (at: number) => { const r = code.find((r) => at >= r.from && at < r.to); return !r ? null : r.kind === "server" && inVm(at - r.base) ? "vm" : r.kind; };
  /** Whether the thread is stopped now; a signal it was stopped for is handed on. */
  const stopped = (tid: number): boolean => {
    for (;;) {
      if (c.waitpid(tid, ptr(status), ALL) !== tid) return false;
      const s = status[0];
      if ((s & 0x7f) === 0) { if (tid === pid) ended = (s >> 8) & 0xff; seized.delete(tid); return false; }
      if ((s & 0xff) !== 0x7f) { if (tid === pid) ended = 128 + (s & 0x7f); seized.delete(tid); return false; }
      if (s >> 16 === 128) return true;
      c.ptrace(CONT, tid, 0n, BigInt((s >> 8) & 0xff));
    }
  };
  /** Signals and ends between two samples. */
  const settle = () => {
    for (const tid of [...seized]) while (c.waitpid(tid, ptr(status), ALL | NOHANG) === tid) {
      const s = status[0];
      if ((s & 0xff) !== 0x7f) { if (tid === pid) ended = (s & 0x7f) === 0 ? (s >> 8) & 0xff : 128 + (s & 0x7f); seized.delete(tid); break; }
      c.ptrace(CONT, tid, 0n, s >> 16 === 128 ? 0n : BigInt((s >> 8) & 0xff));
    }
  };
  const sample = () => {
    for (const name of readdirSync(`/proc/${pid}/task`)) {
      const tid = Number(name);
      if (!seized.has(tid)) { if (Number(c.ptrace(SEIZE, tid, 0n, 0n)) !== 0) throw new Error(`cannot look into thread ${tid} of the server`); seized.add(tid); }
      if (readFileSync(`/proc/${pid}/task/${tid}/stat`, "utf8").split(") ")[1][0] !== "R") continue;
      if (Number(c.ptrace(INTERRUPT, tid, 0n, 0n)) !== 0 || !stopped(tid)) continue;
      c.ptrace(GETREGS, tid, 0n, BigInt(ptr(regs)));
      let who = whose(Number(regs[16]));
      if (who === null) { readMaps(); who = whose(Number(regs[16])); }
      if (who !== "java" && who !== "vm") {
        // A page past the stack's end ends the read early.
        let n = 0;
        try { n = readSync(memory, stack, 0, STACK, Number(regs[19])); } catch {}
        const words = new BigUint64Array(stack.buffer, stack.byteOffset, n >> 3);
        for (const w of words) if (w > 0x1000n && w < 0x800000000000n) { const k = whose(Number(w)); if (k === "java" || k === "vm") { who = "vm"; break; } }
      }
      c.ptrace(CONT, tid, 0n, 0n);
      counts[who === "java" || who === "vm" ? who : "server"]++;
    }
  };
  while (ended === null) {
    settle();
    if (playing && ended === null) {
      if (memory < 0) { memory = openSync(`/proc/${pid}/mem`, "r"); readMaps(); }
      try { sample(); } catch (e) { if ((e as NodeJS.ErrnoException).code !== "ENOENT" && (e as NodeJS.ErrnoException).code !== "ESRCH") throw e; }
    }
    await Bun.sleep(EVERY_MS);
  }
  if (memory >= 0) closeSync(memory);
  writeFileSync(report, JSON.stringify(counts));
  process.exit(ended);
}
