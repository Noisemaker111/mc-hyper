// Client bench numbers: per-segment frame-time percentiles, render/GPU/mesh CPU, driver calls and upload rates from the probe's per-frame JSONL.
type Frame = { i: number; t: number; dt: number; cpu: number; gpu: number | null; calls: number; drawCalls: number; draws: number; verts: number; upload: number; copy: number; mapped: number; texels: number; submits: number; binds: number; mesh: number };
type Threads = { t: number; i: number; cpu: Record<string, number> };
type Mark = { i: number; t: number; label: string };

export type Parsed = { frames: Frame[]; threads: Threads[]; marks: Mark[]; info: Record<string, unknown>[]; notes: Record<string, unknown>[]; hooks: string[]; vram: { i: number; usedKB: number }[]; api: { i: number; counts: Record<string, number> }[]; callers: Record<string, number> };

export function parse(text: string): Parsed {
  const p: Parsed = { frames: [], threads: [], marks: [], info: [], notes: [], hooks: [], vram: [], api: [], callers: {} };
  for (const line of text.split("\n")) {
    if (!line) continue;
    let r: Record<string, unknown>;
    try {
      r = JSON.parse(line);
    } catch {
      continue; // a run killed mid-write leaves one partial line
    }
    if (r.k === "frame") p.frames.push(r as unknown as Frame);
    else if (r.k === "threads") p.threads.push(r as unknown as Threads);
    else if (r.k === "mark") p.marks.push(r as unknown as Mark);
    else if (r.k === "info") p.info.push(r);
    else if (r.k === "note") p.notes.push(r);
    else if (r.k === "hooks") p.hooks = r.methods as string[];
    else if (r.k === "callers") p.callers = r.samples as Record<string, number>;
    else if (r.k === "api") p.api.push(r as unknown as { i: number; counts: Record<string, number> });
    else if (r.k === "vram") p.vram.push(r as unknown as { i: number; usedKB: number });
  }
  p.frames.sort((a, b) => a.i - b.i);
  return p;
}

/** Thread groups by name. Names are the JVM's, the game's and mods' own; unknown names land in "other" and stay visible per thread. */
export function threadGroup(name: string): string {
  if (name === "Render thread") return "render";
  if (name === "Server thread") return "server";
  if (/^hyper-probe/.test(name)) return "probe";
  if (/chunk|section|builder|compile|mesh|Worker-Main|Render Task|Chunk Render/i.test(name)) return "mesh";
  if (/GC|G1|ZGC|Shenandoah|Conc|Refine/i.test(name)) return "gc";
  if (/C1 Compiler|C2 Compiler|CompilerThread|Sweeper/i.test(name)) return "jit";
  if (/IO-Worker|Netty|Download|Server-Worker|IO Worker|Util|Storage/i.test(name)) return "io";
  return "other";
}

const pct = (sorted: number[], p: number) => (sorted.length ? sorted[Math.min(sorted.length - 1, Math.floor((p / 100) * sorted.length))] : NaN);
const mean = (xs: number[]) => (xs.length ? xs.reduce((a, b) => a + b, 0) / xs.length : NaN);
const r2 = (x: number) => (Number.isFinite(x) ? Math.round(x * 100) / 100 : null);

export type SegStats = Record<string, number | string | null | Record<string, number | null>>;

/** Segments run from one "seg:<name>" mark to the next (or the end mark). Holds report their second half only, after meshing settled. */
export function segments(p: Parsed): SegStats[] {
  const segMarks = p.marks.filter((m) => m.label.startsWith("seg:") || m.label === "end");
  const out: SegStats[] = [];
  for (let k = 0; k < segMarks.length; k++) {
    const m = segMarks[k];
    if (!m.label.startsWith("seg:")) continue;
    const name = m.label.slice(4);
    const endI = segMarks[k + 1]?.i ?? p.frames.at(-1)?.i ?? m.i;
    let fs = p.frames.filter((f) => f.i > m.i && f.i <= endI);
    const settled = name === "settle" || name.startsWith("hold");
    if (settled) fs = fs.slice(Math.floor(fs.length / 2));
    if (fs.length < 2) continue;
    out.push({ segment: name, ...frameStats(fs, p.threads), api: apiPerFrame(p, m.i, endI) });
  }
  return out;
}

export function frameStats(fs: Frame[], threads: Threads[]): Record<string, number | null | Record<string, number | null>> {
  const ms = (ns: number) => ns / 1e6;
  const dts = fs.map((f) => ms(f.dt)).sort((a, b) => a - b);
  const cpus = fs.map((f) => ms(f.cpu)).sort((a, b) => a - b);
  const gpus = fs.filter((f) => f.gpu !== null).map((f) => ms(f.gpu!)).sort((a, b) => a - b);
  const t0 = fs[0].t - fs[0].dt, t1 = fs.at(-1)!.t;
  const secs = (t1 - t0) / 1e9;
  const per = (k: keyof Frame) => r2(mean(fs.map((f) => f[k] as number)));
  const rate = (k: keyof Frame) => r2(fs.reduce((n, f) => n + (f[k] as number), 0) / 1e6 / secs);
  // Thread CPU: cumulative samples bracketing the segment.
  const before = [...threads].reverse().find((s) => s.t >= 0 && s.t <= t0) ?? threads.find((s) => s.t >= 0);
  const after = threads.find((s) => s.t >= t1) ?? threads.at(-1);
  const cores: Record<string, number | null> = {};
  if (before && after && after.t > before.t) {
    const wall = after.t - before.t;
    for (const [n, c] of Object.entries(after.cpu)) {
      const g = threadGroup(n);
      cores[g] = (cores[g] ?? 0) + (c - (before.cpu[n] ?? 0)) / wall;
    }
    let total = 0;
    for (const g of Object.keys(cores)) {
      total += cores[g]!;
      cores[g] = r2(cores[g]!);
    }
    cores.total = r2(total);
  }
  return {
    frames: fs.length, secs: r2(secs), fps: r2(fs.length / secs),
    ft_p50: r2(pct(dts, 50)), ft_p95: r2(pct(dts, 95)), ft_p99: r2(pct(dts, 99)), ft_max: r2(dts.at(-1)!),
    cpu_p50: r2(pct(cpus, 50)), cpu_mean: r2(mean(cpus)),
    gpu_p50: gpus.length ? r2(pct(gpus, 50)) : null, gpu_p95: gpus.length ? r2(pct(gpus, 95)) : null,
    calls: per("calls"), drawCalls: per("drawCalls"), draws: per("draws"), verts: per("verts"), binds: per("binds"),
    upload_MBps: rate("upload"), copy_MBps: rate("copy"), mapped_MBps: rate("mapped"), texels_Mps: rate("texels"), submits: per("submits"),
    cores,
  };
}

/** Calls per frame of each hooked API between two marks (the probe writes cumulative counts at every mark). */
export function apiPerFrame(p: Parsed, from: number, to: number): Record<string, number | null> {
  const a = p.api.find((x) => x.i === from), b = p.api.find((x) => x.i === to) ?? p.api.at(-1);
  if (!a || !b || b.i <= a.i) return {};
  const out: Record<string, number | null> = {};
  for (const [k, v] of Object.entries(b.counts)) {
    const d = (v - (a.counts[k] ?? 0)) / (b.i - a.i);
    if (d >= 0.05) out[k] = r2(d);
  }
  return Object.fromEntries(Object.entries(out).sort((x, y) => (y[1] ?? 0) - (x[1] ?? 0)));
}

/** Thread names with their CPU over the whole run, heaviest first (so new names can be grouped). */
export function topThreads(p: Parsed, n = 12): [string, number][] {
  const last = p.threads.at(-1);
  if (!last) return [];
  return Object.entries(last.cpu).sort((a, b) => b[1] - a[1]).slice(0, n).map(([k, v]) => [k, Math.round(v / 1e6)]);
}
