#!/usr/bin/env bun
// Compare two NeoForge construction receipts from the same inputs:
// per entrypoint, before/after milliseconds and any outcome change.
//   bun tools/construction-diff.ts BEFORE_TSV AFTER_TSV [--min-ms 0]
// Rows: mod_id file class outcome ms detail (written by --serve --pack).
// Exits 3 when any outcome changed, so a speed change cannot hide a
// behavior change.
import { readFileSync } from "node:fs";
import { parseArgs } from "node:util";

const { values, positionals } = parseArgs({
  args: Bun.argv.slice(2),
  allowPositionals: true,
  options: { "min-ms": { type: "string", default: "0" } },
});
if (positionals.length !== 2) {
  console.error("usage: construction-diff.ts BEFORE_TSV AFTER_TSV [--min-ms N]");
  process.exit(2);
}
type Row = { mod: string; outcome: string; ms: number; detail: string };
const load = (path: string) => {
  const rows = new Map<string, Row>();
  for (const line of readFileSync(path, "utf8").split(/\r?\n/).slice(1)) {
    if (!line) continue;
    const [mod, , cls, outcome, ms, detail] = line.split("\t");
    rows.set(`${mod}\t${cls}`, { mod, outcome, ms: Number(ms), detail: detail ?? "" });
  }
  return rows;
};
const before = load(positionals[0]);
const after = load(positionals[1]);
const minMs = Number(values["min-ms"]);
let totalBefore = 0, totalAfter = 0, changed = 0;
const lines: string[] = [];
for (const [key, b] of before) {
  const a = after.get(key);
  if (!a) { lines.push(`only before\t${b.mod}\t${b.outcome}\t${b.ms}`); continue; }
  totalBefore += b.ms; totalAfter += a.ms;
  const moved = a.outcome !== b.outcome || (a.outcome === "failed" && a.detail !== b.detail);
  if (moved) changed++;
  if (moved || Math.max(a.ms, b.ms) >= minMs) {
    const ratio = a.ms > 0 ? `${(b.ms / a.ms).toFixed(1)}x` : "-";
    const outcome = moved ? `${b.outcome} -> ${a.outcome}${a.detail ? `: ${a.detail.slice(0, 120)}` : ""}` : a.outcome;
    lines.push(`${b.mod}\t${b.ms} -> ${a.ms} ms\t${ratio}\t${outcome}`);
  }
}
for (const [key, a] of after) if (!before.has(key)) lines.push(`only after\t${a.mod}\t${a.outcome}\t${a.ms}`);
console.log(lines.join("\n"));
const ratio = totalAfter > 0 ? (totalBefore / totalAfter).toFixed(1) : "-";
console.log(`total\t${totalBefore} -> ${totalAfter} ms\t${ratio}x\t${changed} outcome changes`);
process.exit(changed ? 3 : 0);
