#!/usr/bin/env bun
// Server map, step 2 (docs/server-map.md): exercise a modpack with profiling (lived-in base or any bench scenario),
// attach measured main-thread ms/tick to matching `found` rows, and rank candidates before fixing.
//
// Two modes:
//   Attach an existing profile (offline, fast):
//     bun tools/map/exercise.ts map/<corpus>.jsonl --profile <profile.collapsed> [--bench results/<run>.jsonl]
//       [--ticks N] [--interval-ms 1] [--scenario lived-in] [--target pack:atm10-8.7] [--out map/<corpus>.jsonl] [--top 25]
//
//   Run bench.ts with profiling and attach the resulting capture:
//     bun tools/map/exercise.ts map/<corpus>.jsonl --target pack:atm10-8.7 [--scenario lived-in] [--base pipes=2000,...]
//       [--no-wait] [--out map/<corpus>.jsonl] [--top 25]
import { existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { ROOT } from "../lib/machine.ts";
import { main } from "../lib/run.ts";
import type { Row } from "./corpus.ts";
import { attachProfileCost } from "./cost.ts";

const USAGE = [
  "usage:",
  "  bun tools/map/exercise.ts <rows.jsonl> --profile <collapsed> [--bench <result.jsonl>] [--ticks N] [--interval-ms 1] [--scenario S] [--target T] [--out <rows.jsonl>] [--top N]",
  "  bun tools/map/exercise.ts <rows.jsonl> --target <target> [--scenario lived-in] [--base k=v,...] [--no-wait] [--out <rows.jsonl>] [--top N]",
].join("\n");

const args = process.argv.slice(2);
const VALUED = new Set(["--profile", "--bench", "--ticks", "--interval-ms", "--scenario", "--target", "--base", "--out", "--top", "--thread", "--tag", "--heap"]);
const FLAGS = new Set(["--no-wait", "--help"]);
const opt = (k: string) => { const i = args.indexOf(k); return i >= 0 ? args[i + 1] : undefined; };
const unknown = args.filter((a) => a.startsWith("--") && !VALUED.has(a) && !FLAGS.has(a));
if (unknown.length || args.includes("--help")) {
  console.error(unknown.length ? `unknown option ${unknown.join(" ")}\n${USAGE}` : USAGE);
  process.exit(2);
}

const mapFile = args.find((a, i) => !a.startsWith("--") && !VALUED.has(args[i - 1]));
if (!mapFile) { console.error(USAGE); process.exit(2); }
if (!existsSync(mapFile)) { console.error(`exercise cannot run: ${mapFile}: no such file`); process.exit(2); }

const profileArg = opt("--profile");
const benchArg = opt("--bench");
const targetArg = opt("--target");
if (!profileArg && !benchArg && !targetArg) {
  console.error(`exercise needs --profile <collapsed>, --bench <result.jsonl>, or --target <target>\n${USAGE}`);
  process.exit(2);
}

interface BenchInfo {
  file?: string;
  scenario?: string;
  target?: string;
  ticks?: number;
  intervalMs?: number;
  profilePath?: string;
}

function readBenchJsonl(path: string): BenchInfo {
  const lines = readFileSync(path, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l));
  const meta = lines.find((x) => x.type === "run") ?? lines[0] ?? {};
  const summary = lines.find((x) => x.type === "summary");
  const prof = lines.find((x) => x.type === "profile");
  const id = meta.id as string | undefined;
  let profilePath: string | undefined;
  if (id) {
    for (const candidate of [
      join(ROOT, ".runs", "runs", id, "profile.collapsed"),
      join(ROOT, ".runs", "runs", id, "profile.deobf.collapsed"),
    ]) {
      if (existsSync(candidate)) { profilePath = candidate; break; }
    }
  }
  return {
    file: path,
    scenario: meta.scenario,
    target: meta.target,
    ticks: prof?.ticks ?? summary?.ticks,
    intervalMs: prof?.intervalMs ?? 1,
    profilePath,
  };
}

function newestResultAfter(dir: string, sinceMs: number): string | undefined {
  if (!existsSync(dir)) return undefined;
  const files = readdirSync(dir)
    .filter((f) => f.endsWith(".jsonl"))
    .map((f) => ({ path: join(dir, f), mtime: statSync(join(dir, f)).mtimeMs }))
    .filter((f) => f.mtime >= sinceMs - 1000)
    .sort((a, b) => b.mtime - a.mtime);
  return files[0]?.path;
}

function attachAndReport(benchInfo: BenchInfo) {
  const profPath = profileArg ?? benchInfo.profilePath;
  if (!profPath || !existsSync(profPath)) {
    throw new Error(`no collapsed profile found${profPath ? ` (${profPath})` : ""}; pass --profile <profile.collapsed>`);
  }

  const ticks = Number(opt("--ticks") ?? benchInfo.ticks ?? 0);
  if (!Number.isFinite(ticks) || ticks <= 0) {
    throw new Error("missing tick count: pass --ticks N or --bench <results/...jsonl>");
  }

  const intervalMs = Number(opt("--interval-ms") ?? benchInfo.intervalMs ?? 1);
  const scenario = opt("--scenario") ?? benchInfo.scenario ?? "lived-in";
  const target = targetArg ?? benchInfo.target ?? "unknown";
  const topN = Math.max(1, Number(opt("--top") ?? 25));
  const thread = opt("--thread") ?? "[Server thread]";

  const rows: Row[] = readFileSync(mapFile!, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l));
  const profileText = readFileSync(profPath, "utf8");
  const profileRef = benchInfo.file
    ? relative(ROOT, resolve(benchInfo.file)).replaceAll("\\", "/")
    : relative(ROOT, resolve(profPath)).replaceAll("\\", "/");

  const report = attachProfileCost(rows, profileText, {
    scenario,
    target,
    profile: profileRef,
    ticks,
    intervalMs,
    thread,
  }, topN);

  const outPath = opt("--out");
  if (outPath) {
    mkdirSync(dirname(resolve(outPath)), { recursive: true });
    writeFileSync(outPath, report.rows.map((r) => JSON.stringify(r)).join("\n") + (report.rows.length ? "\n" : ""));
  }

  console.log(`exercised ${mapFile} against ${profileRef} (${scenario}, ${target}, ${ticks} ticks, ${report.totalMainSamples} main-thread samples = ${report.mainCpuMsPerTick} ms/tick)`);
  console.log(`matched ${report.measuredCount} of ${rows.length} rows (${report.newlyMeasured} newly measured)`);

  if (report.ranked.length) {
    console.log(`\ntop ${Math.min(topN, report.ranked.length)} measured Server Map rows:`);
    console.log(`  ${"ms/tick".padStart(8)}  ${"self".padStart(7)}  ${"%main".padStart(6)}  ${"id".padEnd(3)}  ${"mod".padEnd(22)}  where  [hot callee]`);
    for (const r of report.ranked.slice(0, topN)) {
      const c = r.cost!;
      const shortCls = r.where.class.split("/").pop() ?? r.where.class;
      const callee = c.hotCallee ? `  -> ${c.hotCallee.split("/").pop()}` : "";
      console.log(`  ${c.msPerTick.toFixed(3).padStart(8)}  ${c.selfMsPerTick.toFixed(3).padStart(7)}  ${(c.pctMain.toFixed(1) + "%").padStart(6)}  ${r.finder.padEnd(3)}  ${r.jar.modId.slice(0, 22).padEnd(22)}  ${shortCls}.${r.where.method}@${r.where.pc}${callee}`);
    }
  } else {
    console.log("\nno Server Map rows appeared in the sampled stacks.");
  }

  if (report.unmapped.length) {
    console.log(`\ntop ${Math.min(15, report.unmapped.length)} unmapped non-JDK hot methods (by self ms/tick):`);
    console.log(`  ${"self".padStart(8)}  ${"incl".padStart(8)}  ${"%main".padStart(6)}  method`);
    for (const u of report.unmapped.slice(0, 15)) {
      console.log(`  ${u.selfMsPerTick.toFixed(3).padStart(8)}  ${u.msPerTick.toFixed(3).padStart(8)}  ${(u.pctMain.toFixed(1) + "%").padStart(6)}  ${u.cls}.${u.method}`);
    }
  }

  if (outPath) console.log(`\nwrote ${report.rows.length} rows to ${outPath}`);
}

if (benchArg || profileArg) {
  let benchInfo: BenchInfo = {};
  if (benchArg) {
    if (!existsSync(benchArg)) { console.error(`--bench ${benchArg}: no such file`); process.exit(2); }
    benchInfo = readBenchJsonl(benchArg);
  }
  try {
    attachAndReport(benchInfo);
  } catch (e) {
    console.error((e as Error).message);
    process.exit(2);
  }
} else {
  const scenario = opt("--scenario") ?? "lived-in";
  const resultsDir = join(ROOT, "results");
  const before = Date.now();
  await main("map-exercise", {}, async (run) => {
    const argv = [
      process.execPath,
      join(ROOT, "tools", "bench.ts"),
      "run",
      "--target", targetArg!,
      "--scenario", scenario,
      "--profile",
      "--tag", opt("--tag") ?? "exercise",
    ];
    if (opt("--base")) argv.push("--base", opt("--base")!);
    if (opt("--heap")) argv.push("--heap", opt("--heap")!);
    if (args.includes("--no-wait")) argv.push("--no-wait");
    const child = run.spawn("bench", argv, { cwd: ROOT, stdout: true });
    const res = await child.exited;
    if (res.code !== 0) throw new Error(`bench failed (${child.describeExit()})`);
    const wrote = child.lines.map((l) => l.match(/wrote\s+(.+?\.jsonl)\b/)?.[1]).filter(Boolean).pop();
    const benchPath = wrote ? resolve(ROOT, wrote) : newestResultAfter(resultsDir, before);
    if (!benchPath || !existsSync(benchPath)) {
      throw new Error("bench finished without producing a readable results/*.jsonl file");
    }
    attachAndReport(readBenchJsonl(benchPath));
  });
}
