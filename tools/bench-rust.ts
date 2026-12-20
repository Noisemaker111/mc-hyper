#!/usr/bin/env bun
// Head-to-head pure-Rust vs stock benchmark receipt harness.
//   bun tools/bench-rust.ts [--profile release|debug] [--world <region-dir>] [--mods <mods-dir>] [--map <map.jsonl>] [--n <3000>] [--bases <4>] [--chaos-ticks <200>] [--with-scale] [--with-lighting] [--out <receipt.json>] [--json]
// Builds only the binaries the requested flags need, times each real subsystem cold,
// parses its real output line, and compares against pinned stock baselines (the stock receipts archived in docs/HISTORY.md).
// Stdout stays at or under 2 KB. Unknown flags exit 2. World and mods paths are explicit CLI flags only.
import { existsSync, mkdirSync, writeFileSync } from "node:fs";
import { dirname, isAbsolute, join, resolve } from "node:path";
import { ROOT, which } from "./lib/machine.ts";
import {
  BENCH_JAVA,
  STOCK_BASELINES,
  USAGE,
  computeComparisons,
  formatSummaryTable,
  parseArgs,
  parseBenchModLine,
  parseChaosBenchOutput,
  parseCorpusAuditLine,
  parseSaveAuditLine,
  parseScaleTable,
  parseTraceLine,
  parseWorldPipelineOutput,
  type BenchOpts,
  type BenchReceipt,
  type ScaleRow,
  type WorldPipelineMetrics,
} from "./lib/bench-rust.ts";

export * from "./lib/bench-rust.ts";

const round2 = (n: number): number => Math.round(n * 100) / 100;

interface TimedRun { exitCode: number; stdout: string; stderr: string; elapsed_ms: number; peak_rss_kb: number | null }

function runTimed(argv: string[], cwd = ROOT): TimedRun {
  const timeBin = existsSync("/usr/bin/time") ? "/usr/bin/time" : null;
  const full = timeBin ? [timeBin, "-v", ...argv] : argv;
  const t0 = performance.now();
  const r = Bun.spawnSync(full, { cwd, stdout: "pipe", stderr: "pipe" });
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

  // 3d. Optional 1,024-chunk terrain gen + full lighting pipeline proof.
  let worldPipeline: WorldPipelineMetrics | undefined;
  if (opts.withLighting) {
    const lightingArgs = [
      cargo, "test", ...profileFlag, "-p", "mchyper-world",
      "--test", "world_pipeline_proof", "--", "--nocapture",
    ];
    const lightingRun = runTimed(lightingArgs, ROOT);
    const parsedWorld = parseWorldPipelineOutput(lightingRun.stdout);
    if (lightingRun.exitCode !== 0 || !parsedWorld) {
      fail("world lighting pipeline failed (exit " + lightingRun.exitCode + "): " + tail(lightingRun.stderr + lightingRun.stdout));
    }
    worldPipeline = parsedWorld;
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
    // The self-check boot is bare sanity only: no world/pack cold boot was measured here, so no boot speedup.
    cold_boot_ms: null,
    bare_sanity_boot_ms: coldBootMs,
    cold_boot_rss_mb: coldRssMb,
    chaos: { ...chaosParsed, elapsed_ms: chaosRun.elapsed_ms },
    trace: { ...traceParsed, elapsed_ms: traceRun.elapsed_ms },
    bench_mod: { ...benchParsed, elapsed_ms: benchRun.elapsed_ms },
    save_audit: saveAudit,
    corpus_audit: corpusAudit,
    ...(scalingRows ? { scaling: scalingRows } : {}),
    ...(worldPipeline ? { worldPipeline } : {}),
    comparisons: computeComparisons({
      bare_sanity_boot_ms: coldBootMs,
      trace: traceParsed,
      benchMod: benchParsed,
      worldPipeline,
    }),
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
