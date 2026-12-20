#!/usr/bin/env bun
// Compare the Rust NeoForge selection with a stock server launch.
//   bun tools/neoforge-discovery.ts SERVER_DIR [--stock-log logs/debug.log] [--universal JAR] [--out DIR]
// Rust selection: crates/mchyper-mmt/examples/neoforge_discovery.rs (no JVM).
// Stock truth: FML's "Found <kind> file" lines minus UniqueModListBuilder losers.
// Third-party launcher services (IDependencyLocator etc.) are reported, not run,
// so files only they add are listed separately. Exit 3 on any other difference.
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { parseArgs } from "node:util";

const { values, positionals } = parseArgs({ args: Bun.argv.slice(2), allowPositionals: true,
  options: { "stock-log": { type: "string" }, universal: { type: "string" }, out: { type: "string" } } });
if (positionals.length !== 1) { console.error("usage: neoforge-discovery.ts SERVER_DIR [--stock-log FILE] [--out DIR]"); process.exit(2); }
const root = resolve(import.meta.dir, "..");
const server = resolve(positionals[0]);
const run = Bun.spawnSync(["cargo", "run", "--locked", "-q", "-p", "mchyper-mmt", "--example", "neoforge_discovery", "--", server,
  ...(values.universal ? [resolve(values.universal)] : [])],
  { cwd: root, stderr: "pipe" });
const notes = run.stderr.toString();
if (run.exitCode !== 0 && run.exitCode !== 3) { console.error(notes); process.exit(2); }
const rust = run.stdout.toString().trim().split(/\r?\n/).filter(Boolean).map(l => l.split("\t"));
const out = values.out ? resolve(values.out) : undefined;
if (out) { mkdirSync(out, { recursive: true }); writeFileSync(join(out, "rust.tsv"), run.stdout); writeFileSync(join(out, "rust-notes.txt"), notes); }
console.log(`rust: ${rust.length} files (${rust.filter(r => r[2] !== "-").length} nested), exit ${run.exitCode}`);
for (const line of notes.split(/\r?\n/).filter(l => /^(service|skipped|error)\t/.test(l))) console.log("  " + line);
if (!values["stock-log"]) process.exit(run.exitCode ?? 0);

const log = readFileSync(resolve(server, values["stock-log"]), "utf8").split(/\r?\n/);
const found = new Map<string, { kind: string; parent: string; locator: string }>();
const firstId = new Map<string, string>();
const winners = new Map<string, string>();
for (const line of log) {
  const f = line.match(/ModDiscoverer\/SCAN\]: Found ([a-z]+) file "([^"]+)" \[(?:parent: ([^,]*), )?locator: ([^\],]*)/);
  if (f) found.set(f[2], { kind: f[1], parent: f[3] === undefined ? "-" : f[3], locator: f[4] });
  const v = line.match(/Found valid mod file (\S+) with \{([^,}]*)/);
  if (v) firstId.set(v[1], v[2]);
  const s = line.match(/Selected file (\S+) for modid (\S+) with version/);
  if (s) winners.set(s[2], s[1]);
}
// UniqueModListBuilder losers, from the stock log alone.
const losers = new Set([...found.keys()].filter(n => {
  const id = firstId.get(n);
  return id !== undefined && winners.has(id) && winners.get(id) !== n;
}));
const unexplained = [...winners.keys()].filter(id => ![...firstId.values()].includes(id));
const builtIn = (l: string) => /production server provider|PathBasedLocator/.test(l);
// A jarinjar file with an empty parent came from a third-party dependency locator.
const serviceOnly = [...found].filter(([, v]) => v.locator === "jarinjar" && v.parent === "").map(([k]) => k);
const stock = [...found].filter(([k, v]) => !builtIn(v.locator) && !losers.has(k));
const rustBy = new Map(rust.map(r => [r[1], r]));
const missing: string[] = [], kind: string[] = [], parent: string[] = [], extra: string[] = [];
for (const [name, v] of stock) {
  const r = rustBy.get(name);
  if (!r) { if (!serviceOnly.includes(name)) missing.push(name); continue; }
  if (r[0] !== v.kind) kind.push(`${name}: stock ${v.kind}, rust ${r[0]}`);
  if (r[2] !== v.parent) parent.push(`${name}: stock ${v.parent}, rust ${r[2]} (${r[4]} bytes across parents)`);
}
for (const r of rust) if (!found.has(r[1]) || losers.has(r[1])) extra.push(r[1]);
const stockMissing = missing;
const report = { stock: stock.length, rust: rust.length, dedupeLosers: [...losers], unexplainedDedupe: unexplained, serviceOnly, missing: stockMissing, extra, kind, parent };
if (out) writeFileSync(join(out, "comparison.json"), JSON.stringify(report, null, 2));
console.log(`stock: ${stock.length} files after de-duplication (${[...losers].join(", ") || "none"} dropped)`);
if (unexplained.length) console.log(`  stock de-duplicated IDs without a mapped file: ${unexplained.join(", ")}`);
console.log(`matched ${stock.length - stockMissing.length - serviceOnly.length}/${stock.length - serviceOnly.length}; missing ${stockMissing.length}, extra ${extra.length}, kind ${kind.length}`);
for (const s of serviceOnly) console.log(`  added only by a third-party launcher service: ${s}`);
for (const s of [...stockMissing.map(n => "missing " + n), ...extra.map(n => "extra " + n), ...kind]) console.log("  " + s);
for (const p of parent) console.log("  supplying parent differs: " + p);
const differ = parent.filter(p => p.includes("(differ"));
process.exit(stockMissing.length || extra.length || kind.length || differ.length || unexplained.length ? 3 : 0);
