// Client bench numbers: per-segment frame-time percentiles, render/GPU/mesh CPU, driver calls and upload rates from the probe's per-frame JSONL.
type Frame = { i: number; t: number; dt: number; cpu: number; gpu: number | null; calls: number; drawCalls: number; draws: number; verts: number; upload: number; copy: number; mapped: number; texels: number; submits: number; binds: number; mesh: number };
type Threads = { t: number; i: number; cpu: Record<string, number> };
type Mark = { i: number; t: number; wall?: number; label: string };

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

/** Holds (and the opening settle) report their second half only, after meshing settled; every other segment reports all of it. */
export const settledOnly = (name: string) => name === "settle" || name.startsWith("hold");

/** Each segment's window: frame index range and wall-clock ms (probe marks carry epoch ms), the half a hold reports included. */
export function segWindows(p: Parsed): { name: string; fromI: number; toI: number; fromWall?: number; toWall?: number }[] {
  const segMarks = p.marks.filter((m) => m.label.startsWith("seg:") || m.label === "end");
  const out: ReturnType<typeof segWindows> = [];
  for (let k = 0; k < segMarks.length; k++) {
    const m = segMarks[k];
    if (!m.label.startsWith("seg:")) continue;
    const e = segMarks[k + 1];
    const name = m.label.slice(4);
    const toI = e?.i ?? p.frames.at(-1)?.i ?? m.i;
    let fromI = m.i, fromWall = m.wall;
    if (settledOnly(name)) {
      fromI = Math.floor((m.i + toI) / 2);
      if (m.wall !== undefined && e?.wall !== undefined) fromWall = (m.wall + e.wall) / 2;
    }
    out.push({ name, fromI, toI, fromWall, toWall: e?.wall });
  }
  return out;
}

/** Segments run from one "seg:<name>" mark to the next (or the end mark). popin names get time-to-drawn from the terrain upload bytes. */
export function segments(p: Parsed, popin: Set<string> = new Set()): SegStats[] {
  const out: SegStats[] = [];
  for (const w of segWindows(p)) {
    const fs = p.frames.filter((f) => f.i > w.fromI && f.i <= w.toI);
    if (fs.length < 2) continue;
    const start = p.marks.find((m) => m.label === `seg:${w.name}`);
    out.push({ segment: w.name, ...frameStats(fs, p.threads), ...(popin.has(w.name) && start ? popinStats(fs, start.t) : {}), api: apiPerFrame(p, start?.i ?? w.fromI, w.toI) });
  }
  return out;
}

/**
 * Time from the segment's start until terrain stops arriving on the GPU. Every config uploads new section meshes as buffer
 * uploads or GPU copies (GL and Vulkan alike), and a still scene with no entities uploads almost nothing per frame, so frames
 * above max(4x the settled tail's median, 32 KB) are terrain uploads. Reports when 50/90/99/100% of those bytes had arrived.
 */
export function popinStats(fs: Frame[], t0: number): Record<string, number | null> {
  const bytes = fs.map((f) => (f.upload ?? 0) + (f.copy ?? 0));
  const tail = bytes.slice(Math.floor(bytes.length * 0.75)).sort((a, b) => a - b);
  const thr = Math.max(4 * pct(tail, 50), 32 * 1024);
  const hits = fs.map((f, k) => ({ t: (f.t - t0) / 1e6, b: bytes[k] })).filter((x) => x.b > thr);
  const total = hits.reduce((n, x) => n + x.b, 0);
  const when = (q: number) => {
    let acc = 0;
    for (const x of hits) if ((acc += x.b) >= q * total) return r2(x.t);
    return null;
  };
  const segEnd = (fs.at(-1)!.t - t0) / 1e6;
  return {
    stream_MB: r2(total / 1e6), upload_frames: hits.length,
    // Terrain still arriving in the segment's last second: the drawn times are lower bounds, not the full fill.
    still_streaming: hits.length && segEnd - hits.at(-1)!.t < 1000 ? 1 : 0,
    drawn50_ms: total ? when(0.5) : null, drawn90_ms: total ? when(0.9) : null, drawn99_ms: total ? when(0.99) : null, drawn100_ms: hits.length ? r2(hits.at(-1)!.t) : null,
  };
}

/** Frame-time histogram edges (ms): fine below 1 ms where uncapped frames live, then the refresh rates players see (240/144/120/60/30 Hz). */
export const HIST_EDGES = [0.25, 0.5, 1, 2, 3, 4.17, 5, 6.94, 8.33, 10, 12.5, 16.7, 25, 33.3, 50, 100];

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
  // Counts per bucket: hist[k] = frames with time <= HIST_EDGES[k] (and above the previous edge); the last bucket is everything longer.
  const hist = new Array(HIST_EDGES.length + 1).fill(0);
  for (const d of dts) {
    const k = HIST_EDGES.findIndex((e) => d <= e);
    hist[k < 0 ? HIST_EDGES.length : k]++;
  }
  const share = (ms: number) => r2((100 * dts.filter((d) => d > ms).length) / dts.length);
  return {
    frames: fs.length, secs: r2(secs), fps: r2(fs.length / secs),
    ft_p50: r2(pct(dts, 50)), ft_p95: r2(pct(dts, 95)), ft_p99: r2(pct(dts, 99)), ft_p999: r2(pct(dts, 99.9)), ft_max: r2(dts.at(-1)!),
    // Share of frames (%) that miss a 144 Hz (6.94 ms) and a 60 Hz (16.7 ms) refresh.
    over144_pct: share(6.94), over60_pct: share(16.7), hist: hist as unknown as Record<string, number>,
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
