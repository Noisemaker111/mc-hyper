#!/usr/bin/env bun
// Server map, step 3 (docs/server-map.md): plan structural fixes (currently F1-indexed-list) for rows in a
// Server Map JSONL file against the mod jars, attaching `fix` specs (verified allocation pc + shapeHash)
// ready for MC Hyper (`-javaagent:mc-hyper.jar=map=<file>,mapMode=fixed`) to apply and shadow-verify.
//
//   bun tools/map/fix.ts map/<corpus>.jsonl --mods <mods-dir> [--finder F1] [--class <substr>]
//        [--measured-only] [--out map/<corpus>.jsonl] [--top 20]
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { parseClass, zipEntries, type ClassFile } from "../lib/jar.ts";
import type { Row } from "./corpus.ts";
import { planF1Row } from "./plan-f1.ts";

const USAGE = "usage: bun tools/map/fix.ts <rows.jsonl> --mods <mods-dir> [--finder F1] [--class <substr>] [--measured-only] [--out <rows.jsonl>] [--top N]";
const args = process.argv.slice(2);
const VALUED = new Set(["--mods", "--finder", "--class", "--out", "--top"]);
const FLAGS = new Set(["--measured-only", "--help"]);
const opt = (k: string) => { const i = args.indexOf(k); return i >= 0 ? args[i + 1] : undefined; };
const unknown = args.filter((a) => a.startsWith("--") && !VALUED.has(a) && !FLAGS.has(a));
if (unknown.length || args.includes("--help")) {
  console.error(unknown.length ? `unknown option ${unknown.join(" ")}\n${USAGE}` : USAGE);
  process.exit(2);
}

const mapFile = args.find((a, i) => !a.startsWith("--") && !VALUED.has(args[i - 1]));
const modsDir = opt("--mods");
if (!mapFile || !modsDir || !existsSync(mapFile) || !existsSync(modsDir)) {
  console.error(USAGE);
  process.exit(2);
}

const finderFilter = opt("--finder") ?? "F1";
const classFilter = opt("--class");
const measuredOnly = args.includes("--measured-only");
const topN = Math.max(1, Number(opt("--top") ?? 20));

const rows: Row[] = readFileSync(mapFile, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l));
const jarClasses = new Map<string, Map<string, ClassFile>>();

function loadJarClasses(r: Row): Map<string, ClassFile> {
  const key = `${r.jar.file}!${r.jar.nested ?? ""}`;
  let m = jarClasses.get(key);
  if (m) return m;
  m = new Map();
  const jarPath = join(modsDir!, r.jar.file);
  if (existsSync(jarPath)) {
    let entries = zipEntries(readFileSync(jarPath));
    if (r.jar.nested) {
      const nested = entries.find((e) => e.name === r.jar.nested);
      entries = nested ? zipEntries(nested.read()) : [];
    }
    for (const e of entries) {
      if (!e.name.endsWith(".class") || e.name.startsWith("META-INF/")) continue;
      try {
        const cf = parseClass(e.read());
        m.set(cf.name, cf);
      } catch { /* ignore unreadable class */ }
    }
  }
  jarClasses.set(key, m);
  return m;
}

let eligible = 0, planned = 0, skipped = 0;
const skipReasons = new Map<string, number>();
const plannedRows: Row[] = [];
const outRows: Row[] = [];

for (const r of rows) {
  const match = r.finder === finderFilter
    && (!classFilter || r.where.class.includes(classFilter))
    && (!measuredOnly || (r.cost != null && r.cost.samples > 0));
  if (!match) {
    outRows.push(r);
    continue;
  }
  eligible++;
  const res = planF1Row(r, loadJarClasses(r));
  if (res.fix) {
    planned++;
    const nextStatus = r.status === "proven" ? "proven" : "fixed";
    const updated: Row = { ...r, status: nextStatus, fix: res.fix as unknown as Record<string, unknown> };
    outRows.push(updated);
    plannedRows.push(updated);
  } else {
    skipped++;
    const reason = (res.reason ?? "unknown").replace(/\b(new@\d+|\d+ allocations.*|[a-z0-9_/$]+\.[a-z0-9_$<>()]+)/gi, "<site>");
    skipReasons.set(reason, (skipReasons.get(reason) ?? 0) + 1);
    outRows.push(r);
  }
}

console.log(`planned ${planned} of ${eligible} ${finderFilter} rows (${skipped} skipped, fail-closed)`);
if (plannedRows.length) {
  console.log(`\nfirst ${Math.min(topN, plannedRows.length)} planned F1 fixes:`);
  for (const r of plannedRows.slice(0, topN)) {
    const f = r.fix as any;
    const cost = r.cost ? ` [${r.cost.msPerTick.toFixed(3)} ms/tick]` : "";
    const sites = (f.allocs as any[]).map((a) => `${a.kind}@${a.class.split("/").pop()}.${a.method}@${a.pc}(${a.shapeHash})`).join(", ");
    console.log(`  ${r.jar.modId.padEnd(20)} ${r.where.class.split("/").pop()}.${r.where.method}@${r.where.pc} -> ${sites}${cost}`);
  }
}
if (skipReasons.size) {
  console.log("\ntop skip reasons:");
  for (const [reason, count] of [...skipReasons].sort((a, b) => b[1] - a[1]).slice(0, 8)) {
    console.log(`  ${String(count).padStart(4)}  ${reason}`);
  }
}

const outPath = opt("--out");
if (outPath) {
  mkdirSync(dirname(resolve(outPath)), { recursive: true });
  writeFileSync(outPath, outRows.map((r) => JSON.stringify(r)).join("\n") + (outRows.length ? "\n" : ""));
  console.log(`\nwrote ${outRows.length} rows to ${outPath}`);
}
