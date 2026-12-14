// Summarises interleaved A/B bench runs (results/*.jsonl) per variant: mean and range of TPS, main CPU ms/tick, wall ms/tick, MSPT, chunks/s, RTT, box load.
//   bun agent/absum.ts --target forge-1.20.1 --scenario heavy --tag p2 [--since 20261210-0930] [--until 20261210-1200] [--md]
import { parseArgs } from "node:util";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

const { values: a } = parseArgs({ options: { target: { type: "string" }, scenario: { type: "string" }, tag: { type: "string" }, since: { type: "string", default: "" }, until: { type: "string", default: "" }, md: { type: "boolean", default: false }, dir: { type: "string", default: join(import.meta.dir, "..", "results") } } });
const rows: { variant: string; file: string; run: any; s: any }[] = [];
for (const f of readdirSync(a.dir!).filter((f) => f.endsWith(".jsonl")).sort()) {
  if (a.since && f < a.since) continue;
  if (a.until && f >= a.until) continue;
  const lines = readFileSync(join(a.dir!, f), "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l));
  const run = lines.find((l) => l.type === "run"), s = lines.find((l) => l.type === "summary");
  if (!run || !s || run.profiled || !run.group) continue;
  if (a.target && run.target !== a.target) continue;
  if (a.scenario && run.scenario !== a.scenario) continue;
  if (a.tag && run.tag !== a.tag) continue;
  rows.push({ variant: run.variant, file: f, run, s });
}
if (!rows.length) throw new Error("no matching A/B runs");
const metrics: [string, (s: any) => number | undefined][] = [
  ["TPS", (s) => s.tps],
  ["main CPU ms/tick", (s) => s.mainCpuMsPerTick],
  ["wall ms/tick", (s) => s.wallMsPerTick],
  ["MSPT avg", (s) => s.mspt?.avg],
  ["MSPT p99", (s) => s.mspt?.p99],
  ["chunks/s", (s) => s.bots?.chunksPerS],
  ["main RTT p50 ms", (s) => s.bots?.mainRttMs?.p50],
  ["main RTT p99 ms", (s) => s.bots?.mainRttMs?.p99],
  ["GC ms/min", (s) => s.gc?.pausePerMinMs],
  ["Netty CPU %", (s) => s.cpu?.netIoPct],
  ["other CPU %", (s) => s.box?.otherCpuPct],
];
const variants = [...new Set(rows.map((r) => r.variant))];
const fmt = (xs: number[]) => {
  const m = xs.reduce((p, c) => p + c, 0) / xs.length;
  const d = (v: number) => (Math.abs(v) >= 100 ? v.toFixed(0) : v.toFixed(2));
  return xs.length > 1 ? `${d(m)} (${d(Math.min(...xs))}–${d(Math.max(...xs))})` : d(m);
};
const table = metrics.map(([name, get]) => [name, ...variants.map((v) => fmt(rows.filter((r) => r.variant === v).map((r) => get(r.s)).filter((x): x is number => typeof x === "number")))]);
const head = ["metric", ...variants.map((v) => `${v} ×${rows.filter((r) => r.variant === v).length}`)];
if (a.md) {
  console.log(`| ${head.join(" | ")} |\n| ${head.map(() => "---").join(" | ")} |`);
  for (const t of table) console.log(`| ${t.join(" | ")} |`);
} else for (const t of [head, ...table]) console.log(t.map((c, i) => (i ? c.padStart(24) : c.padEnd(18))).join(""));
console.log("\nruns (in order):\n" + rows.map((r) => `  ${r.variant.padEnd(10)} results/${r.file}`).join("\n"));
