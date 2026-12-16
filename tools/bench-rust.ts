#!/usr/bin/env bun
// Head-to-head pure-Rust vs stock benchmark receipt harness.
//   bun tools/bench-rust.ts [--profile release|debug] [--world <region-dir>] [--mods <mods-dir>] [--map <map.jsonl>] [--n <3000>] [--with-scale] [--out <receipt.json>] [--json]
// Builds only the binaries the requested flags need, times each real subsystem cold,
// parses its real output line, and compares against pinned stock baselines from STATE.md.
// Stdout stays at or under 2 KB. Unknown flags exit 2. World and mods paths are explicit CLI flags only.
import { existsSync, mkdirSync, writeFileSync } from "node:fs";
import { dirname, isAbsolute, join, resolve } from "node:path";
import { ROOT, which } from "./lib/machine.ts";

export const USAGE =
  "Usage: bun tools/bench-rust.ts [--profile release|debug] [--world <dir>] [--mods <dir>] [--map <map.jsonl>] [--n <3000>] [--bases <4>] [--chaos-ticks <200>] [--with-scale] [--out <receipt.json>] [--json]";

/** Stock ATM10 single-base p50 floor (us) the chaos headline is divided by. */
export const STOCK_ATM10_SINGLE_BASE_P50_US = 207_000;

export const STOCK_BASELINES = {
  vanilla_boot_ms: 17000,
  vanilla_ram_mb: 1100,
  atm10_boot_ms: 158000,
  atm10_ram_mb: 8250,
  atm10_tick_p50_low_us: 76000,
  atm10_tick_p50_high_us: 268000,
} as const;

export interface BenchOpts {
  profile: "release" | "debug";
  world?: string;
  mods?: string;
  map?: string;
  n: number;
  bases: number;
  chaos_ticks: number;
  chaosTicks: number;
  withScale?: boolean;
  out?: string;
  json: boolean;
}

export interface ScaleRow {
  bases: number;
  pipes: number;
  slots: number;
  machines: number;
  entities: number;
  unopt_p50_us: number;
  mchyper_p50_us: number;
  speedup_x: number;
  parity: string;
}

export interface ChaosBenchParsed {
  bases: number;
  pipes: number;
  drawer_slots: number;
  machines: number;
  entities: number;
  links: number;
  ticks: number;
  total_items_conserved: number;
  dupes: number;
  losses: number;
  parity: string;
  unopt_p50_us: number;
  unopt_p95_us: number;
  mchyper_p50_us: number;
  mchyper_p95_us: number;
  p50_speedup_x: number;
  p95_speedup_x: number;
  vs_stock_atm10_single_base_x: number;
}
export type ChaosParsed = ChaosBenchParsed;

export interface TraceParsed { ticks: number; p50_us: number; p95_us: number }
export interface BenchModParsed {
  n: number; result: number; linear_result: number; f1_result: number;
  linear_us: number; f1_us: number; speedup_x: number;
}
export interface SaveAuditParsed { files: number; chunks: number; tags: number; diffs: number; elapsedMs: number }
export interface CorpusAuditParsed {
  jars: number; classes: number; lifted_methods: number; f1_rewritten: number; corpus_hits: number; elapsed_ms: number;
}
export interface Comparisons {
  boot_speedup_vs_vanilla_x: number | null;
  boot_speedup_vs_atm10_x: number | null;
  tick_speedup_vs_atm10_x: number | null;
  f1_speedup_x: number | null;
}
export interface BenchReceipt {
  tool: string;
  profile: string;
  n: number;
  bases: number;
  chaos_ticks: number;
  chaosTicks: number;
  baselines: typeof STOCK_BASELINES;
  cold_boot_ms: number | null;
  bare_sanity_boot_ms: number | null;
  cold_boot_rss_mb: number | null;
  chaos: (ChaosBenchParsed & { elapsed_ms: number }) | null;
  trace: (TraceParsed & { elapsed_ms: number }) | null;
  bench_mod: (BenchModParsed & { elapsed_ms: number }) | null;
  save_audit: (SaveAuditParsed & { elapsed_ms: number }) | null;
  corpus_audit: (CorpusAuditParsed & { elapsed_ms: number }) | null;
  scaling?: ScaleRow[] | null;
  comparisons: Comparisons;
}

const round2 = (n: number): number => Math.round(n * 100) / 100;

function intField(text: string, key: string): number | null {
  const m = text.match(new RegExp("\\b" + key + "=(-?\\d+)"));
  return m ? Number(m[1]) : null;
}
function floatField(text: string, key: string): number | null {
  const m = text.match(new RegExp("\\b" + key + "=(-?[\\d]*\\.?[\\d]+)"));
  return m ? Number(m[1]) : null;
}

/** Parse the trace summary line printed by the server after a --trace-ticks run. */
export function parseTraceLine(text: string): TraceParsed | null {
  const ticks = intField(text, "ticks");
  const p50 = intField(text, "p50_us");
  const p95 = intField(text, "p95_us");
  if (ticks === null || p50 === null || p95 === null) return null;
  return { ticks, p50_us: p50, p95_us: p95 };
}

/** Parse the bench-mod summary line printed by the server for the F1 head-to-head. */
export function parseBenchModLine(text: string): BenchModParsed | null {
  const n = intField(text, "n");
  const result = intField(text, "result");
  const linearUs = intField(text, "linear_us");
  const f1Us = intField(text, "f1_us");
  const speedup = floatField(text, "speedup_x");
  if (n === null || result === null || linearUs === null || f1Us === null || speedup === null) return null;
  return {
    n, result,
    linear_result: intField(text, "linear_result") ?? result,
    f1_result: intField(text, "f1_result") ?? result,
    linear_us: linearUs, f1_us: f1Us, speedup_x: speedup,
  };
}

/** Parse the save-audit summary line (the line starting with files=), ignoring per-file lines. */
export function parseSaveAuditLine(text: string): SaveAuditParsed | null {
  for (const line of text.split("\n")) {
    const t = line.trim();
    if (!t.startsWith("files=")) continue;
    const files = intField(t, "files");
    const chunks = intField(t, "chunks");
    const tags = intField(t, "tags");
    const diffs = intField(t, "diffs");
    const elapsedMs = intField(t, "elapsedMs");
    if (files === null || chunks === null || tags === null || diffs === null || elapsedMs === null) return null;
    return { files, chunks, tags, diffs, elapsedMs };
  }
  return null;
}

/** Parse the corpus-audit one-line summary printed by the mods audit binary. */
export function parseCorpusAuditLine(text: string): CorpusAuditParsed | null {
  for (const line of text.split("\n")) {
    if (!line.includes("jars=") || !line.includes("elapsed_ms=")) continue;
    const jars = intField(line, "jars");
    const classes = intField(line, "classes");
    const lifted = intField(line, "lifted_methods");
    const f1 = intField(line, "f1_rewritten");
    const hits = intField(line, "corpus_hits");
    const elapsed = intField(line, "elapsed_ms");
    if (jars === null || classes === null || lifted === null || f1 === null || hits === null || elapsed === null) return null;
    return { jars, classes, lifted_methods: lifted, f1_rewritten: f1, corpus_hits: hits, elapsed_ms: elapsed };
  }
  return null;
}

/** Parse the `--bench-4base` showcase printed by mchyper-server (format_showcase in chaos_bench.rs). */
export function parseChaosBenchOutput(text: string): ChaosBenchParsed | null {
  const bases = intField(text, "bases");
  const pipes = intField(text, "pipes");
  const drawerSlots = intField(text, "drawer_slots");
  const machines = intField(text, "machines");
  const entities = intField(text, "entities");
  const links = intField(text, "links");
  const ticks = intField(text, "ticks");
  const conserved = intField(text, "total_items_conserved");
  const dupes = intField(text, "dupes");
  const losses = intField(text, "losses");
  const parityMatch = text.match(/\bparity=(\S+)/);
  const unoptP50 = intField(text, "unopt_p50_us");
  const unoptP95 = intField(text, "unopt_p95_us");
  const mchyperP50 = intField(text, "mchyper_p50_us");
  const mchyperP95 = intField(text, "mchyper_p95_us");
  const p50Speedup = floatField(text, "p50_speedup_x");
  const p95Speedup = floatField(text, "p95_speedup_x");
  if (
    bases === null || pipes === null || drawerSlots === null || machines === null ||
    entities === null || links === null || ticks === null || conserved === null ||
    dupes === null || losses === null || !parityMatch ||
    unoptP50 === null || unoptP95 === null || mchyperP50 === null || mchyperP95 === null ||
    p50Speedup === null || p95Speedup === null
  ) return null;
  const vsStock = floatField(text, "vs_stock_atm10_single_base_x");
  return {
    bases, pipes, drawer_slots: drawerSlots, machines, entities, links, ticks,
    total_items_conserved: conserved, dupes, losses, parity: parityMatch[1],
    unopt_p50_us: unoptP50, unopt_p95_us: unoptP95,
    mchyper_p50_us: mchyperP50, mchyper_p95_us: mchyperP95,
    p50_speedup_x: p50Speedup, p95_speedup_x: p95Speedup,
    vs_stock_atm10_single_base_x: vsStock !== null ? round2(vsStock) : (mchyperP50 > 0 ? round2(STOCK_ATM10_SINGLE_BASE_P50_US / mchyperP50) : 0),
  };
}

/** Parse the 1->4->8->16 pipe-delimited scaling table from `mchyper-server --bench-scale`. */
export function parseScaleTable(text: string): ScaleRow[] {
  const rows: ScaleRow[] = [];
  const parseUint = (raw: string): number | null => (/^\d+$/.test(raw) ? Number(raw) : null);
  const parseFloatStrict = (raw: string): number | null => (/^\d+(?:\.\d+)?$/.test(raw) ? Number(raw) : null);
  for (const line of text.split("\n")) {
    const trimmed = line.trim();
    if (!trimmed) continue;
    const cols = trimmed.split("|").map((c) => c.trim());
    if (cols.length !== 9 || cols[0] === "bases") continue;
    const bases = parseUint(cols[0]);
    const pipes = parseUint(cols[1]);
    const slots = parseUint(cols[2]);
    const machines = parseUint(cols[3]);
    const entities = parseUint(cols[4]);
    const unoptP50 = parseUint(cols[5]);
    const mchyperP50 = parseUint(cols[6]);
    const speedupX = parseFloatStrict(cols[7]);
    const parity = cols[8];
    if (
      bases === null || pipes === null || slots === null || machines === null ||
      entities === null || unoptP50 === null || mchyperP50 === null ||
      speedupX === null || !parity
    ) continue;
    rows.push({
      bases, pipes, slots, machines, entities,
      unopt_p50_us: unoptP50, mchyper_p50_us: mchyperP50,
      speedup_x: speedupX, parity,
    });
  }
  return rows;
}

export function computeComparisons(input: {
  cold_boot_ms?: number | null;
  trace?: TraceParsed | null;
  p50_us?: number | null;
  benchMod?: BenchModParsed | null;
  bench_mod?: BenchModParsed | null;
}): Comparisons {
  const boot = input.cold_boot_ms ?? null;
  const p50 = input.trace?.p50_us ?? input.p50_us ?? null;
  const bench = input.benchMod ?? input.bench_mod ?? null;
  return {
    boot_speedup_vs_vanilla_x: boot !== null && boot > 0 ? round2(STOCK_BASELINES.vanilla_boot_ms / boot) : null,
    boot_speedup_vs_atm10_x: boot !== null && boot > 0 ? round2(STOCK_BASELINES.atm10_boot_ms / boot) : null,
    tick_speedup_vs_atm10_x: p50 !== null && p50 > 0 ? round2(STOCK_BASELINES.atm10_tick_p50_low_us / p50) : null,
    f1_speedup_x: bench ? round2(bench.speedup_x) : null,
  };
}

const fmtX = (v: number | null): string => (v === null ? "-" : v.toFixed(2) + "x");

export function formatSummaryTable(r: BenchReceipt): string {
  const lines: string[] = [];
  lines.push("bench-rust profile=" + r.profile + " n=" + r.n + " bases=" + (r.bases ?? "-") + " chaos_ticks=" + (r.chaos_ticks ?? "-") + " (pure Rust, zero JVM)");
  // Headline first: the loaded 4-base chaos showcase, never the bare self-check boot.
  if (r.chaos) {
    const c = r.chaos;
    lines.push("chaos_4base           bases=" + c.bases + " pipes=" + c.pipes + " drawer_slots=" + c.drawer_slots + " machines=" + c.machines + " entities=" + c.entities + " links=" + c.links + " ticks=" + c.ticks);
    lines.push("chaos_parity          parity=" + c.parity + " conserved=" + c.total_items_conserved + " dupes=" + c.dupes + " losses=" + c.losses);
    lines.push("chaos_p50_us          unopt=" + c.unopt_p50_us + " mchyper=" + c.mchyper_p50_us + " speedup_x=" + fmtX(round2(c.p50_speedup_x)) + " vs_stock_atm10_single_base_x=" + fmtX(round2(c.vs_stock_atm10_single_base_x)));
    lines.push("chaos_p95_us          unopt=" + c.unopt_p95_us + " mchyper=" + c.mchyper_p95_us + " speedup_x=" + fmtX(round2(c.p95_speedup_x)));
  } else {
    lines.push("chaos_4base           -             -             -");
  }
  lines.push("metric                rust        stock         speedup");
  lines.push("bare_sanity_boot_ms   " + (r.bare_sanity_boot_ms ?? r.cold_boot_ms ?? "-") + "        17000 vanilla   " + fmtX(r.comparisons.boot_speedup_vs_vanilla_x));
  lines.push("bare_sanity_boot_ms   " + (r.bare_sanity_boot_ms ?? r.cold_boot_ms ?? "-") + "        158000 atm10   " + fmtX(r.comparisons.boot_speedup_vs_atm10_x));
  lines.push("cold_boot_rss_mb      " + (r.cold_boot_rss_mb ?? "-") + "        1100 vanilla   -");
  lines.push("tick_p50_us           " + (r.trace ? r.trace.p50_us : "-") + "        76000 atm10-low " + fmtX(r.comparisons.tick_speedup_vs_atm10_x));
  lines.push("tick_p95_us           " + (r.trace ? r.trace.p95_us : "-") + "        -             -");
  if (r.bench_mod) {
    lines.push("f1_linear_us          " + r.bench_mod.linear_us + "        -             -");
    lines.push("f1_us                 " + r.bench_mod.f1_us + "        -             -");
    lines.push("f1_speedup_x          result=" + r.bench_mod.result + "  linear=" + r.bench_mod.linear_result + " f1=" + r.bench_mod.f1_result + " " + fmtX(r.comparisons.f1_speedup_x));
  } else {
    lines.push("f1_speedup_x          -             -             -");
  }
  if (r.save_audit) {
    const s = r.save_audit;
    lines.push("save_audit            files=" + s.files + " chunks=" + s.chunks + " tags=" + s.tags + " diffs=" + s.diffs + " elapsedMs=" + s.elapsedMs);
  }
  if (r.corpus_audit) {
    const c = r.corpus_audit;
    lines.push("corpus_audit          jars=" + c.jars + " classes=" + c.classes + " lifted=" + c.lifted_methods + " f1_rewritten=" + c.f1_rewritten + " corpus_hits=" + c.corpus_hits + " elapsed_ms=" + c.elapsed_ms);
  }
  if (r.scaling && r.scaling.length > 0) {
    lines.push("scaling               bases pipes slots  mach ent  unopt_us mchyper_us speedup parity");
    for (const s of r.scaling) {
      lines.push(
        ("scale_" + s.bases).padEnd(22) +
        String(s.bases).padEnd(6) +
        String(s.pipes).padEnd(6) +
        String(s.slots).padEnd(7) +
        String(s.machines).padEnd(5) +
        String(s.entities).padEnd(5) +
        String(s.unopt_p50_us).padEnd(9) +
        String(s.mchyper_p50_us).padEnd(11) +
        fmtX(round2(s.speedup_x)).padEnd(8) +
        s.parity
      );
    }
  }
  const joined = lines.join("\n");
  return joined.length <= 2048 ? joined : joined.slice(0, 2045) + "...";
}

/** Pure CLI parser. Throws on unknown flags, missing values, or invalid values. */
export function parseArgs(argv: string[]): BenchOpts {
  const opts: BenchOpts = { profile: "release", n: 3000, bases: 4, chaos_ticks: 200, chaosTicks: 200, json: false };
  const needVal = (flag: string, v: string | undefined): string => {
    if (v === undefined || v.startsWith("--")) throw new Error("Missing value for " + flag);
    return v;
  };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--json") opts.json = true;
    else if (a === "--with-scale" || a === "--scale") opts.withScale = true;
    else if (a === "--profile") {
      const v = needVal(a, argv[++i]);
      if (v !== "release" && v !== "debug") throw new Error("Invalid --profile " + v + " (expected release or debug)");
      opts.profile = v;
    } else if (a === "--world") opts.world = needVal(a, argv[++i]);
    else if (a === "--mods") opts.mods = needVal(a, argv[++i]);
    else if (a === "--map") opts.map = needVal(a, argv[++i]);
    else if (a === "--out") opts.out = needVal(a, argv[++i]);
    else if (a === "--n") {
      const v = needVal(a, argv[++i]);
      const parsed = Number(v);
      if (!Number.isInteger(parsed) || parsed <= 0) throw new Error("Invalid --n " + v + " (expected a positive integer)");
      opts.n = parsed;
    } else if (a === "--bases") {
      const v = needVal(a, argv[++i]);
      const parsed = Number(v);
      if (!Number.isInteger(parsed) || parsed <= 0) throw new Error("Invalid --bases " + v + " (expected a positive integer)");
      opts.bases = parsed;
    } else if (a === "--chaos-ticks") {
      const v = needVal(a, argv[++i]);
      const parsed = Number(v);
      if (!Number.isInteger(parsed) || parsed <= 0) throw new Error("Invalid --chaos-ticks " + v + " (expected a positive integer)");
      opts.chaos_ticks = parsed;
      opts.chaosTicks = parsed;
    } else if (a === "-h" || a === "--help") {
      throw new Error("__HELP__");
    } else throw new Error("Unknown flag: " + a);
  }
  return opts;
}

export const BENCH_JAVA = [
  "import java.util.ArrayList;",
  "import java.util.List;",
  "",
  "public class BenchVisited {",
  "  public static int walkVisited(int n) {",
  "    List<Integer> visited = new ArrayList<>();",
  "    while (visited.size() < n) {",
  "      int i = visited.size();",
  "      if (!visited.contains(i)) { visited.add(i); }",
  "    }",
  "    return visited.size();",
  "  }",
  "}",
  "",
].join("\n");

interface TimedRun { exitCode: number; stdout: string; stderr: string; elapsed_ms: number; peak_rss_kb: number | null }

function runTimed(argv: string[]): TimedRun {
  const timeBin = existsSync("/usr/bin/time") ? "/usr/bin/time" : null;
  const full = timeBin ? [timeBin, "-v", ...argv] : argv;
  const t0 = performance.now();
  const r = Bun.spawnSync(full, { stdout: "pipe", stderr: "pipe" });
  const elapsed = Math.round(performance.now() - t0);
  const stdout = r.stdout ? r.stdout.toString() : "";
  const stderr = r.stderr ? r.stderr.toString() : "";
  let rss: number | null = null;
  const m = stderr.match(/Maximum resident set size \(kbytes\)\s*:\s*(\d+)/);
  if (m) rss = Number(m[1]);
  return { exitCode: r.exitCode ?? 1, stdout, stderr, elapsed_ms: elapsed, peak_rss_kb: rss };
}

function tail(text: string, max = 600): string {
  const t = text.trim();
  return t.length <= max ? t : t.slice(t.length - max);
}

if (import.meta.main) {
  let opts: BenchOpts;
  try {
    opts = parseArgs(process.argv.slice(2));
  } catch (e) {
    const msg = (e as Error).message;
    if (msg === "__HELP__") { console.log(USAGE); process.exit(0); }
    console.error(msg + "\n" + USAGE);
    process.exit(2);
  }

  const abs = (p: string) => (isAbsolute(p) ? p : resolve(process.cwd(), p));
  const binPath = (dir: string, name: string) => join(dir, process.platform === "win32" ? `${name}.exe` : name);
  const worldDir = opts.world ? abs(opts.world) : undefined;
  const modsDir = opts.mods ? abs(opts.mods) : undefined;
  const mapPath = opts.map ? abs(opts.map) : undefined;

  const fail = (msg: string): never => { console.error(msg); process.exit(1); };
  if (worldDir && !existsSync(worldDir)) fail("world dir not found: " + worldDir);
  if (modsDir && !existsSync(modsDir)) fail("mods dir not found: " + modsDir);
  if (mapPath && !existsSync(mapPath)) fail("map file not found: " + mapPath);

  const cargo = which("cargo");
  if (!cargo) fail("cargo not found on PATH: install Rust");

  const profileFlag = opts.profile === "release" ? ["--release"] : [];
  const builds: string[][] = [[cargo, "build", ...profileFlag, "-p", "mchyper-server"]];
  if (worldDir) builds.push([cargo, "build", ...profileFlag, "-p", "mchyper-world", "--example", "real_save_audit"]);
  if (modsDir) builds.push([cargo, "build", ...profileFlag, "-p", "mchyper-mmt", "--example", "atm10_corpus_audit"]);
  for (const argv of builds) {
    const r = Bun.spawnSync(argv, { cwd: ROOT, stdout: "pipe", stderr: "pipe" });
    if (r.exitCode !== 0) fail("build failed: " + argv.join(" ") + ": " + tail(r.stderr ? r.stderr.toString() : ""));

  }

  const binDir = join(ROOT, "target", opts.profile);
  const serverBin = binPath(binDir, "mchyper-server");
  if (!existsSync(serverBin)) fail("server binary not built: " + serverBin);
  const runsDir = join(ROOT, ".runs");
  mkdirSync(runsDir, { recursive: true });

  // 1. Cold boot + self-check.
  const boot = runTimed([serverBin]);
  if (boot.exitCode !== 0 || !boot.stdout.includes("self-check: ok")) {
    fail("cold boot self-check failed (exit " + boot.exitCode + "): " + tail(boot.stderr + boot.stdout));
  }
  const coldBootMs = boot.elapsed_ms;
  const coldRssMb = boot.peak_rss_kb !== null ? round2(boot.peak_rss_kb / 1024) : null;

  // 2. Deterministic 100-tick trace.
  const traceOut = join(runsDir, "bench-trace.json");
  const traceArgs = [serverBin, "--trace-ticks", "100", "--trace-out", traceOut];
  const traceRun = runTimed(traceArgs);
  const traceParsed = parseTraceLine(traceRun.stdout);
  if (traceRun.exitCode !== 0 || !traceParsed) {
    fail("trace run failed (exit " + traceRun.exitCode + "): " + tail(traceRun.stderr + traceRun.stdout));
  }

  // 3. Native F1 vs linear mod loop on a real visited-list source mod.
  const benchJava = join(runsDir, "bench-visited.java");
  writeFileSync(benchJava, BENCH_JAVA);
  const benchRun = runTimed([serverBin, "--bench-mod", benchJava, "--method", "walkVisited", "--n", String(opts.n)]);
  const benchParsed = parseBenchModLine(benchRun.stdout);
  if (benchRun.exitCode !== 0 || !benchParsed) {
    fail("bench-mod run failed (exit " + benchRun.exitCode + "): " + tail(benchRun.stderr + benchRun.stdout));
  }
  if (benchParsed.linear_result !== benchParsed.f1_result || benchParsed.result !== opts.n) {
    fail("bench-mod result mismatch: " + benchRun.stdout.trim().slice(0, 300));
  }

  // 3b. Flagship N-base hooked-up chaos showcase (headline metric).
  const chaosTicks = opts.chaos_ticks ?? opts.chaosTicks ?? 200;
  const chaosRun = runTimed([serverBin, "--bench-4base", "--bases", String(opts.bases), "--ticks", String(chaosTicks)]);
  const chaosParsed = parseChaosBenchOutput(chaosRun.stdout);
  if (chaosRun.exitCode !== 0 || !chaosParsed) {
    fail("chaos bench failed (exit " + chaosRun.exitCode + "): " + tail(chaosRun.stderr + chaosRun.stdout));
  }
  if (chaosParsed.bases !== opts.bases || chaosParsed.ticks !== chaosTicks || chaosParsed.parity !== "EXACT" || chaosParsed.dupes !== 0 || chaosParsed.losses !== 0) {
    fail("chaos bench mismatch: " + chaosRun.stdout.trim().slice(0, 400));
  }

  // 3c. Optional 1->4->8->16 base scaling sweep.
  let scalingRows: ScaleRow[] | undefined;
  if (opts.withScale) {
    const scaleRun = runTimed([serverBin, "--bench-scale", "--ticks", String(chaosTicks)]);
    const parsedScale = parseScaleTable(scaleRun.stdout);
    if (scaleRun.exitCode !== 0 || parsedScale.length === 0) {
      fail("scale bench failed (exit " + scaleRun.exitCode + "): " + tail(scaleRun.stderr + scaleRun.stdout));
    }
    if (parsedScale.some((row) => row.parity !== "EXACT")) {
      fail("scale bench parity mismatch: " + scaleRun.stdout.trim().slice(0, 400));
    }
    scalingRows = parsedScale;
  }

  // 4. Real world save audit.
  let saveAudit: BenchReceipt["save_audit"] = null;
  if (worldDir) {
    const auditBin = binPath(join(binDir, "examples"), "real_save_audit");
    if (!existsSync(auditBin)) fail("save audit binary not built: " + auditBin);
    const run = runTimed([auditBin, worldDir]);
    const parsed = parseSaveAuditLine(run.stdout);
    if (!parsed) fail("save audit parse failed (exit " + run.exitCode + "): " + tail(run.stderr + run.stdout));
    saveAudit = { ...parsed, elapsed_ms: run.elapsed_ms };
  }

  // 5. Real modpack corpus audit.
  let corpusAudit: BenchReceipt["corpus_audit"] = null;
  if (modsDir) {
    const auditBin = binPath(join(binDir, "examples"), "atm10_corpus_audit");
    if (!existsSync(auditBin)) fail("corpus audit binary not built: " + auditBin);
    const args = [auditBin, modsDir];
    if (mapPath) args.push("--map", mapPath);
    const run = runTimed(args);
    const parsed = parseCorpusAuditLine(run.stdout);
    if (!parsed) fail("corpus audit parse failed (exit " + run.exitCode + "): " + tail(run.stderr + run.stdout));
    corpusAudit = { ...parsed, elapsed_ms: run.elapsed_ms };
  }

  const receipt: BenchReceipt = {
    tool: "bench-rust",
    profile: opts.profile,
    n: opts.n,
    bases: opts.bases,
    chaos_ticks: chaosTicks,
    chaosTicks: chaosTicks,
    baselines: STOCK_BASELINES,
    cold_boot_ms: coldBootMs,
    bare_sanity_boot_ms: coldBootMs,
    cold_boot_rss_mb: coldRssMb,
    chaos: { ...chaosParsed, elapsed_ms: chaosRun.elapsed_ms },
    trace: { ...traceParsed, elapsed_ms: traceRun.elapsed_ms },
    bench_mod: { ...benchParsed, elapsed_ms: benchRun.elapsed_ms },
    save_audit: saveAudit,
    corpus_audit: corpusAudit,
    ...(scalingRows ? { scaling: scalingRows } : {}),
    comparisons: computeComparisons({ cold_boot_ms: coldBootMs, trace: traceParsed, benchMod: benchParsed }),
  };

  if (opts.out) {
    const outPath = abs(opts.out);
    mkdirSync(dirname(outPath), { recursive: true });
    writeFileSync(outPath, JSON.stringify(receipt, null, 2) + "\n");
  }

  if (opts.json) console.log(JSON.stringify(receipt));
  else console.log(formatSummaryTable(receipt));
  process.exit(0);
}
