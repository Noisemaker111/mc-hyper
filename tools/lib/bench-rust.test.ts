// bench-rust: pure parsers, comparisons, table formatting and CLI validation.
// No Rust compilation, no subprocess: every sample below is the real output shape
// printed by mchyper-server and the two audit example binaries.
import { expect, test } from "bun:test";
import {
  STOCK_BASELINES,
  USAGE,
  computeComparisons,
  formatSummaryTable,
  parseArgs,
  parseBenchModLine,
  parseCorpusAuditLine,
  parseChaosBenchOutput,
  parseSaveAuditLine,
  parseScaleTable,
  parseTraceLine,
  parseWorldPipelineOutput,
  type BenchReceipt,
  type ScaleRow,
  type WorldPipelineMetrics,
} from "./bench-rust.ts";

const TRACE_LINE =
  "trace written: .runs/bench-trace.json ticks=100 p50_us=8421 p95_us=19337";
const BENCH_LINE =
  "bench-mod method=walkVisited n=3000 result=3000 linear_result=3000 f1_result=3000 linear_us=152400 f1_us=12700 speedup_x=12.00 linear_bytes=512 f1_bytes=472 linear_contains_calls=3000 indexed_contains_calls=3000";
const SAVE_OUT = [
  "/world/region/r.0.0.mca chunks=2809 tags=67648 diffs=0 dataVersion=Some(3955) sections=67416",
  "files=1 chunks=2809 tags=67648 diffs=0 failures=0 elapsedMs=812",
].join("\n");
const CORPUS_LINE =
  "jars=468 java=0 loaders=NeoForge:468 mixin_configs=591 mixin_entries=3267 classes=130092 classes_failed=12 lifted_methods=683180 skipped_methods=4102 f1_rewritten=611 f1_ops=900 map_hits=300 corpus_hits=317 unparseable=0 elapsed_ms=10180";
const CHAOS_OUT = [
  "4-Base Hooked-Up Chaos Showcase",
  "config: bases=4 pipes=800 drawer_slots=8192 machines=64 entities=160 links=16 ticks=200 seed=0x4b4153451211",
  "initial_items=12345 unopt_final_items=12345 mchyper_final_items=12345 total_items_conserved=12345 dupes=0 losses=0 parity=EXACT",
  "unopt:     ticks=200 transferred=5000 crafted=100 links=20 p50_us=10350 p95_us=20700 live_entities=160",
  "mchyper:   ticks=200 transferred=5000 crafted=100 links=20 p50_us=1035 p95_us=2070 live_entities=160",
  "unopt_p50_us=10350 unopt_p95_us=20700 mchyper_p50_us=1035 mchyper_p95_us=2070 p50_speedup_x=10.00 p95_speedup_x=10.00",
  "stock_atm10_ref_p50_us=207000..268000 (single-base reference)",
].join("\n");
const SCALE_OUT = [
  "bases | pipes | slots | machines | entities | unopt_p50_us | mchyper_p50_us | speedup_x | parity",
  "1 | 200 | 2048 | 16 | 40 | 2580 | 258 | 10.00 | EXACT",
  "4 | 800 | 8192 | 64 | 160 | 10350 | 1035 | 10.00 | EXACT",
  "8 | 1600 | 16384 | 128 | 320 | 21200 | 2120 | 10.00 | EXACT",
  "16 | 3200 | 32768 | 256 | 640 | 44800 | 4480 | 10.00 | EXACT",
].join("\n");
const WORLD_PIPELINE_LINE =
  "world_pipeline_1024: chunks=1024 non_air=983040 lit_sections=6144 workers=8 elapsed_ms=381 us_per_chunk=372.1";
const WORLD_PIPELINE_NOISY_OUT = [
  "   Compiling mchyper-world v0.1.0",
  "running 1 test",
  WORLD_PIPELINE_LINE,
  "test world_pipeline_1024 ... ok",
  "",
  "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out",
].join("\r\n");

test("parseTraceLine extracts ticks, p50 and p95 from the real server line", () => {
  expect(parseTraceLine(TRACE_LINE)).toEqual({ ticks: 100, p50_us: 8421, p95_us: 19337 });
});

test("parseTraceLine returns null on garbage instead of inventing numbers", () => {
  expect(parseTraceLine("trace written: nothing here")).toBeNull();
  expect(parseTraceLine("")).toBeNull();
  expect(parseTraceLine("p50_us=5 only")).toBeNull();
});

test("parseBenchModLine extracts linear, f1, speedup and the agreed result", () => {
  const p = parseBenchModLine(BENCH_LINE);
  expect(p).toEqual({
    n: 3000, result: 3000, linear_result: 3000, f1_result: 3000,
    linear_us: 152400, f1_us: 12700, speedup_x: 12,
  });
  expect(p!.linear_result).toBe(p!.f1_result);
  expect(p!.result).toBe(p!.n);
});

test("parseBenchModLine returns null when a required field is missing", () => {
  expect(parseBenchModLine("bench-mod n=3000 result=3000 linear_us=10")).toBeNull();
  expect(parseBenchModLine("unrelated output")).toBeNull();
  // Explicit linear_result / f1_result are required; result is never copied into them.
  expect(parseBenchModLine(BENCH_LINE.replace(" linear_result=3000", ""))).toBeNull();
  expect(parseBenchModLine(BENCH_LINE.replace(" f1_result=3000", ""))).toBeNull();
});

test("parseSaveAuditLine picks the files= summary, not the per-file line", () => {
  expect(parseSaveAuditLine(SAVE_OUT)).toEqual({
    files: 1, chunks: 2809, tags: 67648, diffs: 0, elapsedMs: 812,
  });
});

test("parseSaveAuditLine returns null without a summary line", () => {
  expect(parseSaveAuditLine("/only/per-file.mca chunks=3 tags=9 diffs=0")).toBeNull();
});

test("parseCorpusAuditLine extracts jars, classes, lifted, f1 and corpus hits", () => {
  expect(parseCorpusAuditLine(CORPUS_LINE)).toEqual({
    jars: 468, classes: 130092, lifted_methods: 683180,
    f1_rewritten: 611, corpus_hits: 317, elapsed_ms: 10180,
  });
});

test("parseCorpusAuditLine returns null without the elapsed field", () => {
  expect(parseCorpusAuditLine("jars=1 classes=2 lifted_methods=3")).toBeNull();
});

test("parseChaosBenchOutput extracts the flagship 4-base showcase and derives vs-stock from 207000", () => {
  const p = parseChaosBenchOutput(CHAOS_OUT);
  expect(p).toEqual({
    bases: 4, pipes: 800, drawer_slots: 8192, machines: 64, entities: 160, links: 16, ticks: 200,
    total_items_conserved: 12345, dupes: 0, losses: 0, parity: "EXACT",
    unopt_p50_us: 10350, unopt_p95_us: 20700, mchyper_p50_us: 1035, mchyper_p95_us: 2070,
    p50_speedup_x: 10, p95_speedup_x: 10, vs_stock_atm10_single_base_x: 200,
  });
  expect(p!.vs_stock_atm10_single_base_x).toBe(207000 / p!.mchyper_p50_us);
});

test("parseChaosBenchOutput returns null on garbage or missing parity instead of inventing numbers", () => {
  expect(parseChaosBenchOutput("unrelated output")).toBeNull();
  expect(parseChaosBenchOutput(CHAOS_OUT.replace(" parity=EXACT", ""))).toBeNull();
  expect(parseChaosBenchOutput(CHAOS_OUT.replace("mchyper_p50_us=1035", ""))).toBeNull();
});

test("parseScaleTable extracts 1->4->8->16 base rows and skips header/garbage", () => {
  const rows: ScaleRow[] = parseScaleTable(SCALE_OUT);
  expect(rows).toEqual([
    { bases: 1, pipes: 200, slots: 2048, machines: 16, entities: 40, unopt_p50_us: 2580, mchyper_p50_us: 258, speedup_x: 10, parity: "EXACT" },
    { bases: 4, pipes: 800, slots: 8192, machines: 64, entities: 160, unopt_p50_us: 10350, mchyper_p50_us: 1035, speedup_x: 10, parity: "EXACT" },
    { bases: 8, pipes: 1600, slots: 16384, machines: 128, entities: 320, unopt_p50_us: 21200, mchyper_p50_us: 2120, speedup_x: 10, parity: "EXACT" },
    { bases: 16, pipes: 3200, slots: 32768, machines: 256, entities: 640, unopt_p50_us: 44800, mchyper_p50_us: 4480, speedup_x: 10, parity: "EXACT" },
  ]);
  expect(parseScaleTable("unrelated output\n1 | bad | 2 | 3 | 4 | 5 | 6 | 7 | EXACT")).toEqual([]);
  expect(parseScaleTable("")).toEqual([]);
});

test("parseWorldPipelineOutput extracts 1024-chunk terrain + lighting metrics from noisy cargo test stdout", () => {
  expect(parseWorldPipelineOutput(WORLD_PIPELINE_LINE)).toEqual({
    chunks: 1024,
    non_air: 983040,
    lit_sections: 6144,
    workers: 8,
    elapsed_ms: 381,
    us_per_chunk: 372.1,
  });
  expect(parseWorldPipelineOutput(WORLD_PIPELINE_NOISY_OUT)).toEqual({
    chunks: 1024,
    non_air: 983040,
    lit_sections: 6144,
    workers: 8,
    elapsed_ms: 381,
    us_per_chunk: 372.1,
  });
});

test("parseWorldPipelineOutput returns null on missing or malformed lines", () => {
  expect(parseWorldPipelineOutput("")).toBeNull();
  expect(parseWorldPipelineOutput("unrelated cargo output\ntest result: ok.")).toBeNull();
  expect(parseWorldPipelineOutput("chunks=1024 non_air=1 lit_sections=1 workers=1 elapsed_ms=10 us_per_chunk=10")).toBeNull();
  expect(parseWorldPipelineOutput(WORLD_PIPELINE_LINE.replace(" us_per_chunk=372.1", ""))).toBeNull();
  expect(parseWorldPipelineOutput(WORLD_PIPELINE_LINE.replace("elapsed_ms=381", "elapsed_ms=abc"))).toBeNull();
  expect(parseWorldPipelineOutput(WORLD_PIPELINE_LINE.replace("chunks=1024", "chunks=10.5"))).toBeNull();
  expect(parseWorldPipelineOutput(WORLD_PIPELINE_LINE.replace("us_per_chunk=372.1", "us_per_chunk=12us"))).toBeNull();
});

test("computeComparisons divides the pinned stock baselines by the measured rust numbers", () => {
  const c = computeComparisons({
    cold_boot_ms: 170,
    trace: { ticks: 100, p50_us: 7600, p95_us: 12000 },
    benchMod: parseBenchModLine(BENCH_LINE),
  });
  expect(c.boot_speedup_vs_vanilla_x).toBe(100); // 17000 / 170
  expect(c.boot_speedup_vs_atm10_x).toBeCloseTo(929.41, 2); // 158000 / 170
  expect(c.tick_speedup_vs_atm10_x).toBe(10); // 76000 / 7600
  expect(c.f1_speedup_x).toBe(12);
});

test("computeComparisons never computes boot speedups from bare_sanity_boot_ms", () => {
  const bare = computeComparisons({ bare_sanity_boot_ms: 170 });
  expect(bare.boot_speedup_vs_vanilla_x).toBeNull();
  expect(bare.boot_speedup_vs_atm10_x).toBeNull();
  const both = computeComparisons({ cold_boot_ms: 170, bare_sanity_boot_ms: 999 });
  expect(both.boot_speedup_vs_vanilla_x).toBe(100); // only the real cold_boot_ms counts
});

test("computeComparisons yields null ratios for missing measurements, never NaN or Infinity", () => {
  expect(computeComparisons({})).toEqual({
    boot_speedup_vs_vanilla_x: null,
    boot_speedup_vs_atm10_x: null,
    tick_speedup_vs_atm10_x: null,
    f1_speedup_x: null,
  });
  expect(computeComparisons({ cold_boot_ms: 0, p50_us: 0 }).boot_speedup_vs_vanilla_x).toBeNull();
  expect(computeComparisons({ cold_boot_ms: 0 }).tick_speedup_vs_atm10_x).toBeNull();
});

test("computeComparisons calculates world_gen_light_1024 speedups vs vanilla, heavy-pack and rust ref", () => {
  const wp: WorldPipelineMetrics = parseWorldPipelineOutput(WORLD_PIPELINE_LINE)!;
  const c = computeComparisons({ worldPipeline: wp });
  expect(c.world_speedup_vs_vanilla_x).toBe(100); // 38100 / 381
  expect(c.world_speedup_vs_modpack_x).toBe(228.35); // 87000 / 381
  expect(c.world_speedup_vs_rust_ref_x).toBe(15.75); // 6000 / 381
  const zero = computeComparisons({ worldPipeline: { ...wp, elapsed_ms: 0 } });
  expect(zero.world_speedup_vs_vanilla_x).toBeNull();
  expect(zero.world_speedup_vs_modpack_x).toBeNull();
  expect(zero.world_speedup_vs_rust_ref_x).toBeNull();
});

test("pinned baselines match the STATE.md stock receipts the brief names", () => {
  expect(STOCK_BASELINES.vanilla_boot_ms).toBe(17000);
  expect(STOCK_BASELINES.vanilla_ram_mb).toBe(1100);
  expect(STOCK_BASELINES.atm10_boot_ms).toBe(158000);
  expect(STOCK_BASELINES.atm10_ram_mb).toBe(8250);
  expect(STOCK_BASELINES.atm10_tick_p50_low_us).toBe(76000);
  expect(STOCK_BASELINES.atm10_tick_p50_high_us).toBe(268000);
});

function sampleReceipt(over: Partial<BenchReceipt> = {}): BenchReceipt {
  const trace = { ticks: 100, p50_us: 8421, p95_us: 19337, elapsed_ms: 900 };
  const bench = { ...parseBenchModLine(BENCH_LINE)!, elapsed_ms: 40 };
  return {
    tool: "bench-rust", profile: "release", n: 3000, bases: 4, chaos_ticks: 200, chaosTicks: 200,
    baselines: STOCK_BASELINES,
    cold_boot_ms: 170, bare_sanity_boot_ms: 170, cold_boot_rss_mb: 12.5,
    chaos: { ...parseChaosBenchOutput(CHAOS_OUT)!, elapsed_ms: 250 },
    trace, bench_mod: bench,
    save_audit: { ...parseSaveAuditLine(SAVE_OUT)!, elapsed_ms: 812 },
    corpus_audit: { ...parseCorpusAuditLine(CORPUS_LINE)!, elapsed_ms: 10180 },
    comparisons: computeComparisons({ cold_boot_ms: 170, trace, benchMod: bench }),
    ...over,
  };
}

test("formatSummaryTable stays within 2 KB and shows every subsystem plus speedups", () => {
  const table = formatSummaryTable(sampleReceipt());
  expect(table.length).toBeLessThanOrEqual(2048);
  expect(table).toContain("bare_sanity_boot_ms");
  expect(table).not.toContain("\ncold_boot_ms");
  // chaos headline comes first, before the bare sanity boot rows
  expect(table.indexOf("chaos_4base")).toBeGreaterThan(-1);
  expect(table.indexOf("chaos_4base")).toBeLessThan(table.indexOf("bare_sanity_boot_ms"));
  expect(table).toContain("chaos_p50_us");
  expect(table).toContain("vs_stock_atm10_single_base_x=200.00x");
  expect(table).toContain("parity=EXACT");
  expect(table).toContain("100.00x"); // boot vs vanilla 17000/170
  expect(table).toContain("tick_p50_us");
  expect(table).toContain("f1_speedup_x");
  expect(table).toContain("save_audit");
  expect(table).toContain("chunks=2809");
  expect(table).toContain("corpus_audit");
  expect(table).toContain("corpus_hits=317");
  expect(table).toContain("result=3000");
});

test("formatSummaryTable handles absent audits without crashing", () => {
  const table = formatSummaryTable(sampleReceipt({
    save_audit: null, corpus_audit: null, trace: null, bench_mod: null, chaos: null,
    cold_boot_ms: null, bare_sanity_boot_ms: null, cold_boot_rss_mb: null,
    comparisons: computeComparisons({}),
  }));
  expect(table.length).toBeLessThanOrEqual(2048);
  expect(table).not.toContain("NaN");
});

test("formatSummaryTable renders 1->4->8->16 scaling rows within 2 KB", () => {
  const table = formatSummaryTable(sampleReceipt({ scaling: parseScaleTable(SCALE_OUT) }));
  expect(table.length).toBeLessThanOrEqual(2048);
  expect(table).toContain("scaling");
  expect(table).toContain("scale_1");
  expect(table).toContain("scale_4");
  expect(table).toContain("scale_8");
  expect(table).toContain("scale_16");
  expect(table).toContain("32768");
  expect(table).toContain("10.00x");
  expect(table).not.toEndWith("...");
});

test("formatSummaryTable renders world_gen_light_1024 with speedups and stays within 2 KB", () => {
  const wp = parseWorldPipelineOutput(WORLD_PIPELINE_LINE)!;
  const trace = { ticks: 100, p50_us: 8421, p95_us: 19337, elapsed_ms: 900 };
  const bench = { ...parseBenchModLine(BENCH_LINE)!, elapsed_ms: 40 };
  const table = formatSummaryTable(sampleReceipt({
    scaling: parseScaleTable(SCALE_OUT),
    worldPipeline: wp,
    comparisons: computeComparisons({ cold_boot_ms: 170, trace, benchMod: bench, worldPipeline: wp }),
  }));
  expect(table.length).toBeLessThanOrEqual(2048);
  expect(table).not.toEndWith("...");
  expect(table).toContain("world_gen_light_1024");
  expect(table).toContain("elapsed_ms=381");
  expect(table).toContain("us_per_chunk=372.1");
  expect(table).toContain("vs_vanilla_38100ms=100.00x");
  expect(table).toContain("vs_modpack_87000ms=228.35x");
  expect(table).toContain("vs_rust_ref_6000ms=15.75x");
});

test("parseArgs defaults to release profile, n=3000, bases=4 and chaos_ticks=200", () => {
  expect(parseArgs([])).toEqual({ profile: "release", n: 3000, bases: 4, chaos_ticks: 200, chaosTicks: 200, json: false });
});

test("parseArgs accepts every documented flag", () => {
  expect(parseArgs([
    "--profile", "debug", "--world", "/w/region", "--mods", "/m/mods",
    "--map", "map/x.jsonl", "--n", "500", "--bases", "4", "--chaos-ticks", "200", "--with-scale", "--with-lighting", "--out", ".runs/r.json", "--json",
  ])).toEqual({
    profile: "debug", world: "/w/region", mods: "/m/mods",
    map: "map/x.jsonl", n: 500, bases: 4, chaos_ticks: 200, chaosTicks: 200, withScale: true, withLighting: true, out: ".runs/r.json", json: true,
  });
  expect(parseArgs(["--scale"])).toMatchObject({ withScale: true });
  expect(parseArgs(["--with-lighting"])).toMatchObject({ withLighting: true });
  expect(USAGE).toContain("--with-lighting");
});

test("parseArgs rejects unknown flags, missing values and invalid values", () => {
  expect(() => parseArgs(["--bogus"])).toThrow("Unknown flag: --bogus");
  expect(() => parseArgs(["positional"])).toThrow("Unknown flag: positional");
  expect(() => parseArgs(["--world"])).toThrow("Missing value for --world");
  expect(() => parseArgs(["--world", "--json"])).toThrow("Missing value for --world");
  expect(() => parseArgs(["--profile", "fast"])).toThrow("Invalid --profile fast");
  expect(() => parseArgs(["--n", "0"])).toThrow("Invalid --n 0");
  expect(() => parseArgs(["--n", "-3"])).toThrow("Invalid --n -3");
  expect(() => parseArgs(["--n", "abc"])).toThrow("Invalid --n abc");
  expect(() => parseArgs(["--n", "1.5"])).toThrow("Invalid --n 1.5");
  expect(() => parseArgs(["--bases", "0"])).toThrow("Invalid --bases 0");
  expect(() => parseArgs(["--bases", "abc"])).toThrow("Invalid --bases abc");
  expect(() => parseArgs(["--chaos-ticks", "0"])).toThrow("Invalid --chaos-ticks 0");
  expect(() => parseArgs(["--chaos-ticks"])).toThrow("Missing value for --chaos-ticks");
});
