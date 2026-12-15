#!/usr/bin/env bun
// Server map, step 4 (docs/server-map.md): summarize a Server Map JSONL corpus (status breakdown, finder counts,
// top measured hotspots, planned/proven fixes, and top mods) in the terminal or as a standalone HTML report.
//
//   bun tools/map/show.ts map/<corpus>.jsonl [--top 25] [--finder F1] [--status measured] [--html .runs/map.html]
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { basename, dirname, resolve } from "node:path";
import type { Row } from "./corpus.ts";
import { SHAPES, type FinderId } from "./finders.ts";

const USAGE = "usage: bun tools/map/show.ts <rows.jsonl> [--top N] [--finder F1|F2|F3|F4] [--status found|measured|fixed|proven|rejected] [--html <file.html>]";
const args = process.argv.slice(2);
const VALUED = new Set(["--top", "--finder", "--status", "--html"]);
const opt = (k: string) => { const i = args.indexOf(k); return i >= 0 ? args[i + 1] : undefined; };
if (args.includes("--help")) { console.log(USAGE); process.exit(0); }
const mapFile = args.find((a, i) => !a.startsWith("--") && !VALUED.has(args[i - 1]));
if (!mapFile || !existsSync(mapFile)) { console.error(USAGE); process.exit(2); }

const allRows: Row[] = readFileSync(mapFile, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l));
const finderFilter = opt("--finder");
const statusFilter = opt("--status");
const topN = Math.max(1, Number(opt("--top") ?? 25));

const rows = allRows.filter((r) =>
  (!finderFilter || r.finder === finderFilter) &&
  (!statusFilter || r.status === statusFilter),
);

const byStatus: Record<string, number> = {};
const byFinder: Record<string, number> = {};
const byMod = new Map<string, { rows: number; measured: number; fixed: number; proven: number; ms: number }>();

for (const r of rows) {
  byStatus[r.status] = (byStatus[r.status] ?? 0) + 1;
  byFinder[r.finder] = (byFinder[r.finder] ?? 0) + 1;
  const m = byMod.get(r.jar.modId) ?? { rows: 0, measured: 0, fixed: 0, proven: 0, ms: 0 };
  m.rows++;
  if (r.cost && r.cost.samples > 0) { m.measured++; m.ms += r.cost.msPerTick; }
  if (r.fix) m.fixed++;
  if (r.status === "proven") m.proven++;
  byMod.set(r.jar.modId, m);
}

const measured = rows.filter((r) => r.cost && r.cost.samples > 0)
  .sort((a, b) => (b.cost!.msPerTick - a.cost!.msPerTick) || (b.score - a.score));
const withFix = rows.filter((r) => !!r.fix)
  .sort((a, b) => ((b.cost?.msPerTick ?? -1) - (a.cost?.msPerTick ?? -1)) || (b.score - a.score));

const pct = (n: number, d: number) => d > 0 ? `${((100 * n) / d).toFixed(1)}%` : "0.0%";

console.log(`Server Map: ${mapFile} (${rows.length} rows across ${byMod.size} mods)`);
console.log(`  status: ${Object.entries(byStatus).map(([k, v]) => `${k}=${v}`).join("  ") || "none"}`);
console.log(`  finder: ${(Object.keys(SHAPES) as FinderId[]).map((f) => `${f}=${byFinder[f] ?? 0}`).join("  ")}`);
console.log(`  fixes:  ${withFix.length} planned (${pct(withFix.length, rows.length)}), ${byStatus.proven ?? 0} proven`);

if (measured.length) {
  console.log(`\ntop ${Math.min(topN, measured.length)} measured hotspots (by main-thread ms/tick):`);
  console.log(`  ${"ms/tick".padStart(8)}  ${"%main".padStart(6)}  ${"id".padEnd(3)}  ${"status".padEnd(8)}  ${"mod".padEnd(20)}  method`);
  for (const r of measured.slice(0, topN)) {
    const c = r.cost!;
    console.log(`  ${c.msPerTick.toFixed(3).padStart(8)}  ${(c.pctMain.toFixed(1) + "%").padStart(6)}  ${r.finder.padEnd(3)}  ${r.status.padEnd(8)}  ${r.jar.modId.slice(0, 20).padEnd(20)}  ${r.where.class.split("/").pop()}.${r.where.method}@${r.where.pc}`);
  }
}

if (withFix.length) {
  console.log(`\ntop ${Math.min(topN, withFix.length)} planned/proven fixes:`);
  for (const r of withFix.slice(0, topN)) {
    const f = r.fix as any;
    const ms = r.cost ? `${r.cost.msPerTick.toFixed(3)} ms/tick` : `score ${r.score}`;
    console.log(`  [${r.status.padEnd(6)}] ${r.finder} ${r.jar.modId.slice(0, 20).padEnd(20)} ${r.where.class.split("/").pop()}.${r.where.method} -> ${f.family} (${f.kind}) [${ms}]`);
  }
}

const topMods = [...byMod.entries()]
  .sort((a, b) => (b[1].ms - a[1].ms) || (b[1].rows - a[1].rows))
  .slice(0, 12);
console.log(`\ntop ${topMods.length} mods:`);
for (const [mod, s] of topMods) {
  const msPart = s.ms > 0 ? `  ${s.ms.toFixed(2)} ms/tick` : "";
  console.log(`  ${mod.slice(0, 24).padEnd(24)} rows=${String(s.rows).padStart(3)}  measured=${String(s.measured).padStart(3)}  fixed=${String(s.fixed).padStart(3)}  proven=${String(s.proven).padStart(3)}${msPart}`);
}

const htmlPath = opt("--html");
if (htmlPath) {
  const esc = (s: string) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
  const tableRows = (measured.length ? measured : rows.slice().sort((a, b) => b.score - a.score)).slice(0, 200).map((r) => `
    <tr>
      <td>${esc(r.finder)}</td>
      <td><span class="st st-${esc(r.status)}">${esc(r.status)}</span></td>
      <td>${esc(r.jar.modId)}</td>
      <td><code>${esc(r.where.class.split("/").pop() + "." + r.where.method)}@${r.where.pc}</code></td>
      <td class="num">${r.cost ? r.cost.msPerTick.toFixed(3) : "—"}</td>
      <td class="num">${r.cost ? r.cost.pctMain.toFixed(1) + "%" : "—"}</td>
      <td>${r.fix ? esc(String((r.fix as any).family ?? "yes")) : "—"}</td>
    </tr>`).join("");
  const html = `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>MC Hyper Server Map — ${esc(basename(mapFile))}</title>
<style>
  body { font-family: system-ui, -apple-system, sans-serif; background: #0f1115; color: #e6e8ec; margin: 24px; }
  h1 { margin: 0 0 8px; font-size: 22px; }
  .meta { color: #9aa3b2; margin-bottom: 18px; }
  .cards { display: flex; gap: 12px; flex-wrap: wrap; margin-bottom: 20px; }
  .card { background: #181c24; border: 1px solid #262c38; border-radius: 8px; padding: 12px 16px; min-width: 120px; }
  .card .v { font-size: 22px; font-weight: 700; }
  .card .k { font-size: 12px; color: #9aa3b2; }
  table { width: 100%; border-collapse: collapse; font-size: 13px; }
  th, td { text-align: left; padding: 8px 10px; border-bottom: 1px solid #232834; }
  th { color: #9aa3b2; font-weight: 600; }
  .num { text-align: right; font-variant-numeric: tabular-nums; }
  .st { padding: 2px 6px; border-radius: 4px; font-size: 11px; font-weight: 600; }
  .st-found { background: #262c38; color: #c5ccd8; }
  .st-measured { background: #3b2f16; color: #f5c26b; }
  .st-fixed { background: #1a2f4b; color: #7cb7ff; }
  .st-proven { background: #163626; color: #5ee39a; }
  .st-rejected { background: #3b1c20; color: #f28b95; }
</style></head><body>
<h1>MC Hyper Server Map — ${esc(basename(mapFile))}</h1>
<div class="meta">${rows.length} rows · ${byMod.size} mods · ${measured.length} measured · ${withFix.length} planned fixes · ${byStatus.proven ?? 0} proven</div>
<div class="cards">
  <div class="card"><div class="v">${byFinder.F1 ?? 0}</div><div class="k">F1 linear list</div></div>
  <div class="card"><div class="v">${byFinder.F2 ?? 0}</div><div class="k">F2 network walk</div></div>
  <div class="card"><div class="v">${byFinder.F3 ?? 0}</div><div class="k">F3 notify loop</div></div>
  <div class="card"><div class="v">${byFinder.F4 ?? 0}</div><div class="k">F4 slot scan</div></div>
</div>
<table><thead><tr><th>Finder</th><th>Status</th><th>Mod</th><th>Location</th><th class="num">ms/tick</th><th class="num">% main</th><th>Fix</th></tr></thead>
<tbody>${tableRows}</tbody></table>
</body></html>`;
  mkdirSync(dirname(resolve(htmlPath)), { recursive: true });
  writeFileSync(htmlPath, html);
  console.log(`\nwrote HTML report to ${htmlPath}`);
}
