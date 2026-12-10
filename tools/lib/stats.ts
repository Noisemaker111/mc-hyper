// Small stats helpers for bench results: percentiles, mean, spread, and cgroup / box CPU counters.
import { readFileSync, existsSync } from "node:fs";

export function pct(sorted: number[], p: number) {
  if (!sorted.length) return null;
  const i = Math.min(sorted.length - 1, Math.max(0, Math.ceil((p / 100) * sorted.length) - 1));
  return sorted[i];
}
export const mean = (a: number[]) => (a.length ? a.reduce((x, y) => x + y, 0) / a.length : null);
export function summary(values: number[], digits = 2) {
  const s = [...values].sort((a, b) => a - b);
  const r = (v: number | null) => (v === null ? null : Number(v.toFixed(digits)));
  return { n: s.length, avg: r(mean(s)), p50: r(pct(s, 50)), p95: r(pct(s, 95)), p99: r(pct(s, 99)), max: r(s.length ? s[s.length - 1] : null) };
}
export function stdev(a: number[]) {
  const m = mean(a);
  if (m === null || a.length < 2) return 0;
  return Math.sqrt(a.reduce((x, y) => x + (y - m) ** 2, 0) / (a.length - 1));
}

/** cgroup v2 CPU usage in microseconds for a systemd --user unit (scope). */
export function cgroupCpuUs(cgPath: string): number {
  const f = `/sys/fs/cgroup${cgPath}/cpu.stat`;
  if (!existsSync(f)) return NaN;
  const m = readFileSync(f, "utf8").match(/usage_usec (\d+)/);
  return m ? Number(m[1]) : NaN;
}
export function cgroupMemBytes(cgPath: string): number {
  const f = `/sys/fs/cgroup${cgPath}/memory.current`;
  return existsSync(f) ? Number(readFileSync(f, "utf8")) : NaN;
}

/** Whole-box busy and total jiffies from /proc/stat, for the box's own load during a run. */
export function boxCpu() {
  const p = readFileSync("/proc/stat", "utf8").split("\n")[0].trim().split(/\s+/).slice(1).map(Number);
  const idle = p[3] + p[4];
  const total = p.reduce((a, b) => a + b, 0);
  return { busy: total - idle, total };
}
export const loadavg = () => Number(readFileSync("/proc/loadavg", "utf8").split(" ")[0]);

/** Read/write syscalls and CPU ticks per thread group (comm with digits folded) of a process, from /proc (no ptrace). */
/** Per thread group (digits in the name -> #): syscalls and bytes from /proc task io, and user vs kernel CPU (clock ticks)
 * from task stat. Kernel time on the network threads bounds what any transport change (io_uring, bypass) can save. */
export type ThreadIo = { syscr: number; syscw: number; rchar: number; wchar: number; utime: number; stime: number };
export function threadIo(pid: number): Map<string, ThreadIo> {
  const out = new Map<string, ThreadIo>();
  const { readdirSync } = require("node:fs");
  let tids: string[] = [];
  try { tids = readdirSync(`/proc/${pid}/task`); } catch { return out; }
  for (const tid of tids) {
    try {
      const comm = readFileSync(`/proc/${pid}/task/${tid}/comm`, "utf8").trim().replace(/\d+/g, "#");
      const io = Object.fromEntries(readFileSync(`/proc/${pid}/task/${tid}/io`, "utf8").trim().split("\n").map((l) => { const [k, v] = l.split(": "); return [k, Number(v)]; }));
      const st = readFileSync(`/proc/${pid}/task/${tid}/stat`, "utf8");
      const f = st.slice(st.lastIndexOf(")") + 2).split(" "); // f[0] is field 3 (state): utime = field 14, stime = 15
      const g = out.get(comm) ?? { syscr: 0, syscw: 0, rchar: 0, wchar: 0, utime: 0, stime: 0 };
      g.syscr += io.syscr; g.syscw += io.syscw; g.rchar += io.rchar; g.wchar += io.wchar;
      g.utime += Number(f[11]); g.stime += Number(f[12]);
      out.set(comm, g);
    } catch {}
  }
  return out;
}
