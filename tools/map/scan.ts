#!/usr/bin/env bun
// Server map, step 1 (docs/server-map.md): read every mod jar of a server's mods folder, bytecode only, no server,
// and write a `found` row for every match of every finder (F1-F4, tools/map/finders.ts).
//
//   bun tools/map/scan.ts <mods-dir | jar...> --out map/<corpus>.jsonl [--expect map/<corpus>.expect.json]
//        [--libs <libraries-dir>] [--jdk <jdk-home>] [--workers N]
//
// Jars nested under META-INF/jarjar are scanned as jars of their own (each row names its sha256). Supertypes from the
// game and loader come from the server's libraries folder (default: the `libraries` folder beside the mods folder)
// and JDK types from java.base of a JDK with jmods (default: the newest under ~/.mmt/jdks); both are read lazily.
// --expect lists rows a corpus must contain (the cases in docs/real-lag.md) and prints where each one is matched.
import { existsSync, readdirSync, statSync, writeFileSync, mkdirSync, readFileSync } from "node:fs";
import { join, dirname, resolve, basename } from "node:path";
import { cpus } from "node:os";
import { JDKS } from "../lib/machine.ts";
import { Corpus, jdkWithJmods, type Row } from "./corpus.ts";
import { SHAPES, type FinderId } from "./finders.ts";
import type { JarResult } from "./jarscan.ts";

const USAGE = "usage: bun tools/map/scan.ts <mods-dir | jar...> [--out <rows.jsonl>] [--expect <cases.json>] [--libs <dir>] [--jdk <dir>] [--workers N]";
const args = process.argv.slice(2);
const opt = (k: string) => { const i = args.indexOf(k); return i >= 0 ? args[i + 1] : undefined; };
const VALUED = new Set(["--out", "--expect", "--libs", "--jdk", "--workers"]);
const unknown = args.filter((a, i) => a.startsWith("--") && !VALUED.has(a) && a !== "--help");
if (unknown.length || args.includes("--help")) { console.error(unknown.length ? `unknown option ${unknown.join(" ")}\n${USAGE}` : USAGE); process.exit(2); }
const inputs = args.filter((a, i) => !a.startsWith("--") && !VALUED.has(args[i - 1]));
if (!inputs.length) { console.error(USAGE); process.exit(2); }

// ---- preflight: every input readable before any work ----
const problems: string[] = [];
const jars: string[] = [];
for (const p of inputs) {
  if (!existsSync(p)) { problems.push(`${p}: no such file or folder`); continue; }
  if (statSync(p).isDirectory()) jars.push(...readdirSync(p).filter((f) => f.endsWith(".jar")).sort().map((f) => join(p, f)));
  else if (p.endsWith(".jar")) jars.push(p);
  else problems.push(`${p}: not a jar or a folder of jars`);
}
const firstDir = inputs.find((p) => existsSync(p) && statSync(p).isDirectory());
const libs = opt("--libs") ?? (firstDir && existsSync(join(firstDir, "..", "libraries")) ? join(firstDir, "..", "libraries") : undefined);
if (opt("--libs") && !existsSync(opt("--libs")!)) problems.push(`--libs ${opt("--libs")}: no such folder`);
const jdk = opt("--jdk") ?? jdkWithJmods(JDKS);
if (opt("--jdk") && !existsSync(join(opt("--jdk")!, "jmods", "java.base.jmod"))) problems.push(`--jdk ${opt("--jdk")}: no jmods/java.base.jmod (a full JDK, not a JRE)`);
const expectPath = opt("--expect");
if (expectPath && !existsSync(expectPath)) problems.push(`--expect ${expectPath}: no such file`);
if (!jars.length && !problems.length) problems.push(`no .jar files in ${inputs.join(", ")}`);
if (problems.length) { console.error(`scan cannot run:\n  ${problems.join("\n  ")}`); process.exit(2); }

const workersN = Math.max(1, Math.min(jars.length, Number(opt("--workers") ?? cpus().length)));
const t0 = performance.now();

// ---- scan jars on workers, biggest first so the tail is short ----
jars.sort((a, b) => statSync(b).size - statSync(a).size);
const results: JarResult[] = [];
const failed: string[] = [];
let jarMsMax = 0, jarMsMaxName = "";
await new Promise<void>((done) => {
  let next = 0, busy = 0;
  const pool: Worker[] = [];
  const feed = (w: Worker) => {
    if (next >= jars.length) { w.terminate(); if (--busy === 0) done(); return; }
    w.postMessage({ path: jars[next++] });
  };
  for (let i = 0; i < workersN; i++) {
    const w = new Worker(new URL("./worker.ts", import.meta.url).href);
    w.onmessage = (ev: MessageEvent<{ path: string; ms: number; json?: string; error?: string }>) => {
      const m = { ...ev.data, results: ev.data.json ? (JSON.parse(ev.data.json) as JarResult[]) : undefined };
      if (m.error) failed.push(`${basename(m.path)}: ${m.error}`);
      else results.push(...m.results!);
      if (m.ms > jarMsMax) { jarMsMax = m.ms; jarMsMaxName = basename(m.path); }
      feed(w);
    };
    w.onerror = (e) => { failed.push(`worker: ${e.message}`); feed(w); };
    pool.push(w);
    busy++;
    feed(w);
  }
});
const tScan = performance.now();

// ---- settle against the corpus ----
const corpus = new Corpus();
for (const j of jars) corpus.setModPath(basename(j), j);
const seen = new Set<string>();
const unique: JarResult[] = [];
results.sort((a, b) => a.file.localeCompare(b.file) || (a.nested ?? "").localeCompare(b.nested ?? ""));
for (const r of results) { if (seen.has(r.sha256)) continue; seen.add(r.sha256); unique.push(r); corpus.addJar(r); }
if (libs) corpus.addLibraries(libs);
const jdkOk = jdk ? corpus.addJdk(jdk) : false;
const rows: Row[] = [];
for (const r of unique) for (const c of r.candidates) { const row = corpus.settle(r, c); if (row) rows.push(row); }
rows.sort((a, b) => a.finder.localeCompare(b.finder) || a.jar.modId.localeCompare(b.jar.modId) || a.where.class.localeCompare(b.where.class) || a.where.method.localeCompare(b.where.method) || a.where.desc.localeCompare(b.where.desc) || a.where.pc - b.where.pc);
const tSettle = performance.now();

const out = opt("--out");
if (out) { mkdirSync(dirname(resolve(out)), { recursive: true }); writeFileSync(out, rows.map((r) => JSON.stringify(r)).join("\n") + (rows.length ? "\n" : "")); }

// ---- census ----
const n = (x: number) => x.toLocaleString("en-US");
const sum = (f: (r: JarResult) => number) => unique.reduce((s, r) => s + f(r), 0);
const errors = unique.flatMap((r) => r.errors.map((e) => `${r.nested ?? r.file}: ${e}`));
console.log(`scanned ${n(jars.length)} jars (${n(unique.filter((r) => r.nested).length)} nested, ${n(results.length - unique.length)} duplicate copies skipped): ${n(sum((r) => r.classes))} classes, ${n(sum((r) => r.methods))} methods with code`);
console.log(`time ${((tSettle - t0) / 1000).toFixed(1)} s: read and analyse ${((tScan - t0) / 1000).toFixed(1)} s on ${workersN} workers (slowest jar ${jarMsMaxName} ${(jarMsMax / 1000).toFixed(1)} s), settle ${((tSettle - tScan) / 1000).toFixed(1)} s against ${n(corpus.libraryJars)} library jars${jdkOk ? ` and ${basename(jdk!)} java.base` : ", no JDK (JDK element types stay unknown)"}`);
if (failed.length || errors.length || sum((r) => r.unreadable)) console.log(`not analysed: ${failed.length} jars, ${errors.length} methods, ${sum((r) => r.unreadable)} unreadable entries${[...failed, ...errors].slice(0, 5).map((x) => `\n  ${x}`).join("")}`);
const tally = (rs: Row[], f: (r: Row) => unknown) => { const m = new Map<string, number>(); for (const r of rs) { const k = String(f(r)); m.set(k, (m.get(k) ?? 0) + 1); } return [...m].sort((a, b) => b[1] - a[1]).map(([k, v]) => `${k} ${n(v)}`).join(", "); };
for (const id of Object.keys(SHAPES) as FinderId[]) {
  const rs = rows.filter((r) => r.finder === id);
  const mods = new Set(rs.map((r) => r.jar.modId)).size;
  console.log(`\n${id} ${SHAPES[id]}: ${n(rs.length)} rows in ${n(new Set(rs.map((r) => `${r.jar.sha256}:${r.where.class}.${r.where.method}${r.where.desc}`)).size)} methods of ${mods} mods`);
  if (id === "F1") {
    console.log(`  variant: ${tally(rs, (r) => r.facts.variant)}`);
    console.log(`  element equality: ${tally(rs, (r) => String(r.facts.elementEquality).replace(/:.*/, ""))}`);
    console.log(`  list escapes: ${tally(rs, (r) => ((r.facts.escapes as string[]) ?? []).length ? "yes" : "no")}`);
  }
  if (id === "F3") {
    console.log(`  callee declared by: ${tally(rs, (r) => r.facts.calleeHere ? "this jar" : String(r.facts.calleeDeclaredBy).replace(/^.*\((.*)\)$/, "$1").replace(/^mod:.*/, "another mod"))}`);
    const ns = [...corpus.notSafe].sort((a, b) => b[1] - a[1]);
    console.log(`  dropped ${n(ns.reduce((s, x) => s + x[1], 0))} candidates whose callee is not repeat-safe, e.g. ${ns.slice(0, 4).map(([k, v]) => `${k} (${v})`).join("; ")}`);
  }
  if (id === "F4") console.log(`  per attempt: ${tally(rs, (r) => (r.facts.loop as any).perAttempt)}`);
  console.log(`  top mods: ${tally(rs, (r) => r.jar.modId).split(", ").slice(0, 8).join(", ")}`);
}
if (out) console.log(`\nwrote ${n(rows.length)} rows to ${out}`);

if (expectPath) {
  const cases: { case: string; finder: FinderId; class: string; method?: string }[] = JSON.parse(readFileSync(expectPath, "utf8"));
  console.log(`\nexpected cases (${expectPath}):`);
  let missed = 0;
  for (const c of cases) {
    const hit = rows.filter((r) => r.finder === c.finder && r.where.class === c.class && (!c.method || r.where.method === c.method));
    if (!hit.length) missed++;
    console.log(`  ${hit.length ? "MATCHED" : "MISSED "} ${c.finder} ${c.case}`);
    for (const h of hit.slice(0, 3)) console.log(`      ${h.jar.modId} ${h.jar.version} ${h.where.class.split("/").pop()}.${h.where.method}@${h.where.pc} ${summary(h)}`);
    if (hit.length > 3) console.log(`      (+${hit.length - 3} more rows)`);
  }
  if (missed) process.exitCode = 1;
}

function summary(r: Row): string {
  const f = r.facts as any;
  if (r.finder === "F1") return `${f.call.split(".").slice(-1)[0].replace(/\(.*/, "")} on ${f.on.kind} ${f.on.type?.split("/").pop() ?? ""} (${f.variant}, loop in ${f.loop.in}, element ${f.element?.split("/").pop() ?? "?"}: ${f.elementEquality})`;
  if (r.finder === "F3") return `${f.call.replace(/^.*\//, "")} once per element (${f.loop.in}${f.loop.chain ? ` via ${f.loop.chain.map((x: string) => x.replace(/^.*\/([^/]+)\.(\w+|<init>)\(.*@/, "$1.$2@")).join(" -> ")}` : ""})`;
  if (r.finder === "F2") return `walks ${f.worklist.type?.split("/").pop()} from ${(f.entries ?? []).length} callbacks`;
  return `${f.container.type.split("/").pop()}.${f.bound} x ${f.perIndex.join(",")} (${f.loop.perAttempt})`;
}
