// Pure parsers, pinned baselines, speedup calculations, table formatting, and CLI option validation
// for tools/bench-rust.ts. Zero I/O or subprocess dependencies.

export const USAGE =
  "Usage: bun tools/bench-rust.ts [--profile release|debug] [--world <dir>] [--mods <dir>] [--map <map.jsonl>] [--n <3000>] [--bases <4>] [--chaos-ticks <200>] [--with-scale] [--with-lighting] [--out <receipt.json>] [--json]";

/** Stock ATM10 single-base p50 floor (us) the chaos headline is divided by. */
export const STOCK_ATM10_SINGLE_BASE_P50_US = 207_000;

export const STOCK_BASELINES = {
  vanilla_boot_ms: 17000,
  vanilla_ram_mb: 1100,
  atm10_boot_ms: 158000,
  atm10_ram_mb: 8250,
  atm10_tick_p50_low_us: 76000,
  atm10_tick_p50_high_us: 268000,
  vanilla_world_1024_ms: 38100,
  modpack_world_1024_ms: 87000,
  rust_ref_world_1024_ms: 6000,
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
  withLighting?: boolean;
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

export interface WorldPipelineMetrics {
  chunks: number;
  non_air: number;
  lit_sections: number;
  workers: number;
  elapsed_ms: number;
  us_per_chunk: number;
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
  world_speedup_vs_vanilla_x?: number | null;
  world_speedup_vs_modpack_x?: number | null;
  world_speedup_vs_rust_ref_x?: number | null;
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
  worldPipeline?: WorldPipelineMetrics | null;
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
function strictUintField(text: string, key: string): number | null {
  const m = text.match(new RegExp("(?:^|\\s)" + key + "=(\\S+)"));
  if (!m || !/^\d+$/.test(m[1])) return null;
  const n = Number(m[1]);
  return Number.isSafeInteger(n) ? n : null;
}
function strictUfloatField(text: string, key: string): number | null {
  const m = text.match(new RegExp("(?:^|\\s)" + key + "=(\\S+)"));
  if (!m || !/^\d+(?:\.\d+)?$/.test(m[1])) return null;
  const n = Number(m[1]);
  return Number.isFinite(n) ? n : null;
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
  const linearResult = intField(text, "linear_result");
  const f1Result = intField(text, "f1_result");
  const linearUs = intField(text, "linear_us");
  const f1Us = intField(text, "f1_us");
  const speedup = floatField(text, "speedup_x");
  if (
    n === null || result === null || linearResult === null || f1Result === null ||
    linearUs === null || f1Us === null || speedup === null
  ) return null;
  return {
    n, result,
    linear_result: linearResult,
    f1_result: f1Result,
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

/** Parse `world_pipeline_1024: chunks=... non_air=... lit_sections=... workers=... elapsed_ms=... us_per_chunk=...`. */
export function parseWorldPipelineOutput(stdout: string): WorldPipelineMetrics | null {
  for (const rawLine of stdout.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!/\bworld_pipeline_1024:/.test(line)) continue;
    const chunks = strictUintField(line, "chunks");
    const nonAir = strictUintField(line, "non_air");
    const litSections = strictUintField(line, "lit_sections");
    const workers = strictUintField(line, "workers");
    const elapsedMs = strictUfloatField(line, "elapsed_ms");
    const usPerChunk = strictUfloatField(line, "us_per_chunk");
    if (
      chunks === null || nonAir === null || litSections === null ||
      workers === null || elapsedMs === null || usPerChunk === null
    ) {
      return null;
    }
    return {
      chunks,
      non_air: nonAir,
      lit_sections: litSections,
      workers,
      elapsed_ms: elapsedMs,
      us_per_chunk: usPerChunk,
    };
  }
  return null;
}

export function computeComparisons(input: {
  /** Only a real world/pack cold boot may produce boot speedups; bare self-check boots are not comparable. */
  cold_boot_ms?: number | null;
  /** Accepted so callers can pass a receipt field, but deliberately ignored for boot ratios. */
  bare_sanity_boot_ms?: number | null;
  trace?: TraceParsed | null;
  p50_us?: number | null;
  benchMod?: BenchModParsed | null;
  bench_mod?: BenchModParsed | null;
  worldPipeline?: WorldPipelineMetrics | null;
}): Comparisons {
  const boot = input.cold_boot_ms ?? null;
  const p50 = input.trace?.p50_us ?? input.p50_us ?? null;
  const bench = input.benchMod ?? input.bench_mod ?? null;
  const wp = input.worldPipeline ?? null;
  const base: Comparisons = {
    boot_speedup_vs_vanilla_x: boot !== null && boot > 0 ? round2(STOCK_BASELINES.vanilla_boot_ms / boot) : null,
    boot_speedup_vs_atm10_x: boot !== null && boot > 0 ? round2(STOCK_BASELINES.atm10_boot_ms / boot) : null,
    tick_speedup_vs_atm10_x: p50 !== null && p50 > 0 ? round2(STOCK_BASELINES.atm10_tick_p50_low_us / p50) : null,
    f1_speedup_x: bench ? round2(bench.speedup_x) : null,
  };
  if (wp) {
    base.world_speedup_vs_vanilla_x = wp.elapsed_ms > 0 ? round2(STOCK_BASELINES.vanilla_world_1024_ms / wp.elapsed_ms) : null;
    base.world_speedup_vs_modpack_x = wp.elapsed_ms > 0 ? round2(STOCK_BASELINES.modpack_world_1024_ms / wp.elapsed_ms) : null;
    base.world_speedup_vs_rust_ref_x = wp.elapsed_ms > 0 ? round2(STOCK_BASELINES.rust_ref_world_1024_ms / wp.elapsed_ms) : null;
  }
  return base;
}

const fmtX = (v: number | null | undefined): string => (v === null || v === undefined ? "-" : v.toFixed(2) + "x");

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
  if (r.worldPipeline) {
    const wp = r.worldPipeline;
    const vsVanilla = r.comparisons.world_speedup_vs_vanilla_x ??
      (wp.elapsed_ms > 0 ? round2(STOCK_BASELINES.vanilla_world_1024_ms / wp.elapsed_ms) : null);
    const vsModpack = r.comparisons.world_speedup_vs_modpack_x ??
      (wp.elapsed_ms > 0 ? round2(STOCK_BASELINES.modpack_world_1024_ms / wp.elapsed_ms) : null);
    const vsRustRef = r.comparisons.world_speedup_vs_rust_ref_x ??
      (wp.elapsed_ms > 0 ? round2(STOCK_BASELINES.rust_ref_world_1024_ms / wp.elapsed_ms) : null);
    lines.push(
      "world_gen_light_1024  elapsed_ms=" + wp.elapsed_ms +
      " us_per_chunk=" + wp.us_per_chunk +
      " chunks=" + wp.chunks +
      " workers=" + wp.workers +
      " vs_vanilla_38100ms=" + fmtX(vsVanilla) +
      " vs_modpack_87000ms=" + fmtX(vsModpack) +
      " vs_rust_ref_6000ms=" + fmtX(vsRustRef)
    );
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
    else if (a === "--with-lighting") opts.withLighting = true;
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
