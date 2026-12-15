#!/usr/bin/env bun
// <1s, $0 tiered regression sieve for AOT mod runs: scan a corpus of jars, classes and Java sources,
// compare against a saved baseline, and gate Rust sources on unfinished stubs.
//   bun tools/aot-bucket.ts [--tier 0|1|2] [--corpus <dir|file>] [--baseline <json>] [--save-baseline <json>] [--check-stubs <dir>] [--json]
// Tier 0 (the default) is the checked-in fixture corpus under tools/map/fixtures, so it runs with no JVM.
// Tier 1 is the compiled fixture classes; tier 2 is an explicit --corpus (real artifacts). Unknown flags exit 2.
import { createHash } from "node:crypto";
import { existsSync, readFileSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { basename, join, relative } from "node:path";
import { ROOT } from "./lib/machine.ts";
import { parseClass, zipEntries, type ClassFile } from "./lib/jar.ts";
import { analyzeMethod, shapeHash } from "./map/bytecode.ts";
import { scoopJavaSource } from "./mod-scoop.ts";

export type BucketKind = "jar" | "class" | "java";
export type BucketItem = {
  name: string;
  kind: BucketKind;
  methods: number;
  unsupportedOpcodes: string[];
  scanMs: number;
  shapeHashesCount: number;
};
export type Bucket = { tier: number; corpus: string; items: BucketItem[] };
export type BucketLike = BucketItem[] | { tier?: number; items?: BucketItem[] };

export type StubHit = { path: string; line: number; kind: string; text: string };
export type StubReport = { stubs: StubHit[]; total: number; byKind: Record<string, number> };

export type DiffRow = {
  name: string;
  kind: BucketKind;
  status: "same" | "changed" | "new" | "removed" | "regression";
  methodsBefore: number | null;
  methodsAfter: number | null;
  methodsDelta: number | null;
  shapeBefore: number | null;
  shapeAfter: number | null;
  shapeDelta: number | null;
  newUnsupported: string[];
  scanMsDelta: number | null;
  reasons: string[];
};
export type BucketDiff = { ok: boolean; rows: DiffRow[]; regressions: DiffRow[]; counts: Record<string, number> };

const round2 = (n: number): number => Math.round(n * 100) / 100;

function topUnsupported(counts: Map<string, number>): string[] {
  return [...counts.entries()].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0])).slice(0, 5).map(([op]) => op);
}

function classStats(cf: ClassFile): { methods: number; unsupported: Map<string, number>; hashes: Set<string> } {
  const unsupported = new Map<string, number>();
  const hashes = new Set<string>();
  for (const m of cf.methods) {
    if (!m.code) continue;
    try { hashes.add(shapeHash(cf.cp, m.code.bytes)); } catch { /* counted below via analyze */ }
    try {
      analyzeMethod(cf, m);
    } catch (e) {
      const msg = (e as Error).message;
      const op = msg.match(/opcode\s+(\d+)/)?.[1] ?? msg.slice(0, 40);
      const key = `op${op}`;
      unsupported.set(key, (unsupported.get(key) ?? 0) + 1);
    }
  }
  return { methods: cf.methods.length, unsupported, hashes };
}

function itemForClass(name: string, buf: Buffer): BucketItem {
  const t0 = performance.now();
  const cf = parseClass(buf);
  const s = classStats(cf);
  return { name: cf.name || name, kind: "class", methods: s.methods, unsupportedOpcodes: topUnsupported(s.unsupported), scanMs: round2(performance.now() - t0), shapeHashesCount: s.hashes.size };
}

function itemForJar(name: string, buf: Buffer): BucketItem {
  const t0 = performance.now();
  let methods = 0;
  const unsupported = new Map<string, number>();
  const hashes = new Set<string>();
  for (const e of zipEntries(buf)) {
    if (!e.name.endsWith(".class") || e.name.startsWith("META-INF/") || e.name.endsWith("module-info.class") || e.name.endsWith("package-info.class")) continue;
    let cf: ClassFile;
    try { cf = parseClass(e.read()); } catch { continue; }
    const s = classStats(cf);
    methods += s.methods;
    for (const h of s.hashes) hashes.add(h);
    for (const [k, v] of s.unsupported) unsupported.set(k, (unsupported.get(k) ?? 0) + v);
  }
  return { name, kind: "jar", methods, unsupportedOpcodes: topUnsupported(unsupported), scanMs: round2(performance.now() - t0), shapeHashesCount: hashes.size };
}

function itemForJava(name: string, text: string): BucketItem {
  const t0 = performance.now();
  const scoop = scoopJavaSource(text, basename(name));
  const hashes = new Set(scoop.methods.map((m) => createHash("sha256").update(m.signature).digest("hex").slice(0, 16)));
  return { name, kind: "java", methods: scoop.methods.length, unsupportedOpcodes: [], scanMs: round2(performance.now() - t0), shapeHashesCount: hashes.size };
}

export function walkFiles(path: string): string[] {
  const st = statSync(path);
  if (st.isFile()) return [path];
  const out: string[] = [];
  const rec = (d: string): void => {
    for (const e of readdirSync(d, { withFileTypes: true })) {
      const p = join(d, e.name);
      if (e.isDirectory()) rec(p);
      else if (e.isFile() && (e.name.endsWith(".jar") || e.name.endsWith(".class") || e.name.endsWith(".java"))) out.push(p);
    }
  };
  rec(path);
  return out.sort();
}

export function defaultCorpus(tier: number): string {
  if (tier === 1) return join(ROOT, "tools", "map", "fixtures", "classes");
  return join(ROOT, "tools", "map", "fixtures");
}

/** Scan every jar, class and Java file under the corpus (a file or a directory tree). */
export function scanBucket(corpus: string, tier = 0): Bucket {
  const files = walkFiles(corpus);
  const items: BucketItem[] = [];
  for (const f of files) {
    const rel = relative(corpus, f);
    const display = statSync(corpus).isDirectory() ? rel.split("\\").join("/") : basename(f);
    try {
      if (f.endsWith(".java")) items.push(itemForJava(display, readFileSync(f, "utf8")));
      else if (f.endsWith(".jar")) items.push(itemForJar(basename(f), readFileSync(f)));
      else if (f.endsWith(".class")) items.push(itemForClass(display, readFileSync(f)));
    } catch {
      items.push({ name: display, kind: f.endsWith(".java") ? "java" : f.endsWith(".jar") ? "jar" : "class", methods: 0, unsupportedOpcodes: ["unreadable"], scanMs: 0, shapeHashesCount: 0 });
    }
  }
  items.sort((a, b) => a.name.localeCompare(b.name) || a.kind.localeCompare(b.kind));
  return { tier, corpus, items };
}

function itemsOf(x: BucketLike): BucketItem[] {
  if (Array.isArray(x)) return x;
  return x.items ?? [];
}

/** 1-line-per-item delta. A regression is a removed item, fewer methods or shape hashes, or a new unsupported opcode. */
export function diffBucket(current: BucketLike, baseline: BucketLike): BucketDiff {
  const cur = new Map(itemsOf(current).map((i) => [`${i.kind}:${i.name}`, i]));
  const base = new Map(itemsOf(baseline).map((i) => [`${i.kind}:${i.name}`, i]));
  const keys = [...new Set([...cur.keys(), ...base.keys()])].sort();
  const rows: DiffRow[] = [];
  for (const k of keys) {
    const a = cur.get(k);
    const b = base.get(k);
    const item = a ?? b!;
    const newUnsupported = a && b ? a.unsupportedOpcodes.filter((o) => !b.unsupportedOpcodes.includes(o)) : [];
    const reasons: string[] = [];
    if (a && b) {
      if (a.methods < b.methods) reasons.push(`methods ${b.methods}->${a.methods}`);
      if (a.shapeHashesCount < b.shapeHashesCount) reasons.push(`shapeHashes ${b.shapeHashesCount}->${a.shapeHashesCount}`);
      if (newUnsupported.length) reasons.push(`new unsupported ${newUnsupported.join(",")}`);
    }
    let status: DiffRow["status"];
    if (!a) { status = "regression"; reasons.push("removed"); }
    else if (!b) status = "new";
    else if (reasons.length) status = "regression";
    else if (a.methods !== b.methods || a.shapeHashesCount !== b.shapeHashesCount || a.unsupportedOpcodes.join(",") !== b.unsupportedOpcodes.join(",")) status = "changed";
    else status = "same";
    rows.push({
      name: item.name,
      kind: item.kind,
      status,
      methodsBefore: b?.methods ?? null,
      methodsAfter: a?.methods ?? null,
      methodsDelta: a && b ? a.methods - b.methods : null,
      shapeBefore: b?.shapeHashesCount ?? null,
      shapeAfter: a?.shapeHashesCount ?? null,
      shapeDelta: a && b ? a.shapeHashesCount - b.shapeHashesCount : null,
      newUnsupported,
      scanMsDelta: a && b ? round2(a.scanMs - b.scanMs) : null,
      reasons,
    });
  }
  const regressions = rows.filter((r) => r.status === "regression");
  const counts: Record<string, number> = {};
  for (const r of rows) counts[r.status] = (counts[r.status] ?? 0) + 1;
  return { ok: regressions.length === 0, rows, regressions, counts };
}

// ---- Rust stub gate ----

function blankNonCode(text: string): string {
  const out: string[] = [];
  let i = 0;
  const blank = (c: string) => out.push(c === "\n" ? "\n" : " ");
  while (i < text.length) {
    const c = text[i], n = text[i + 1] ?? "";
    if (c === "/" && n === "/") { blank(c); blank(n); i += 2; while (i < text.length && text[i] !== "\n") { blank(text[i]); i++; } continue; }
    if (c === "/" && n === "*") {
      blank(c); blank(n); i += 2;
      let depth = 1;
      while (i < text.length && depth > 0) {
        if (text[i] === "/" && text[i + 1] === "*") { blank(text[i]); blank(text[i + 1]); i += 2; depth++; }
        else if (text[i] === "*" && text[i + 1] === "/") { blank(text[i]); blank(text[i + 1]); i += 2; depth--; }
        else { blank(text[i]); i++; }
      }
      continue;
    }
    if (c === '"' || c === "'") {
      // strings and char literals: blank the contents, keep the quotes' shape only as spaces via blank()
      const q = c; blank(c); i++;
      while (i < text.length && text[i] !== q) {
        if (text[i] === "\\") { blank(text[i]); i++; if (i < text.length) { blank(text[i]); i++; } }
        else { blank(text[i]); i++; }
      }
      if (i < text.length) { blank(text[i]); i++; }
      continue;
    }
    out.push(c); i++;
  }
  return out.join("");
}

function blankRange(chars: string[], from: number, to: number): void {
  for (let i = from; i <= to && i < chars.length; i++) if (chars[i] !== "\n") chars[i] = " ";
}

/** Blank every #[cfg(test)] item (module or function) so test-only bodies never trip the gate. */
function blankTestItems(code: string): string {
  const chars = [...code];
  const text = chars.join("");
  for (const m of text.matchAll(/#\[\s*cfg\s*\(\s*test\s*\)\s*\]/g)) {
    const start = m.index ?? 0;
    let j = (m.index ?? 0) + m[0].length;
    // skip further attributes, visibility and the item keyword line up to the opening brace
    while (j < text.length && text[j] !== "{") {
      if (text[j] === ";") { j = text.length; break; }
      j++;
    }
    if (j >= text.length) { blankRange(chars, start, start + m[0].length - 1); continue; }
    let depth = 0;
    let end = j;
    for (let i = j; i < text.length; i++) {
      if (text[i] === "{") depth++;
      else if (text[i] === "}") { depth--; if (depth === 0) { end = i; break; } }
    }
    blankRange(chars, start, end);
  }
  return chars.join("");
}

const STUB_PATTERNS: { kind: string; re: RegExp }[] = [
  { kind: "todo", re: /\btodo!\s*\(/g },
  { kind: "unimplemented", re: /\bunimplemented!\s*\(/g },
  { kind: "silent-swallow", re: /\bErr\s*\(\s*_\s*\)\s*=>\s*(?:\{\s*\}|\(\s*\))/g },
  { kind: "silent-swallow", re: /\blet\s+_\s*=/g },
];

/** Scan Rust sources for unfinished stubs, excluding #[cfg(test)] items. Line numbers are 1-based. */
export function scanStubsInRust(files: { path: string; text: string }[]): StubReport {
  const stubs: StubHit[] = [];
  for (const f of files) {
    const rawLines = f.text.split("\n");
    const code = blankTestItems(blankNonCode(f.text));
    for (const { kind, re } of STUB_PATTERNS) {
      re.lastIndex = 0;
      let m: RegExpExecArray | null;
      while ((m = re.exec(code)) !== null) {
        const line = code.slice(0, m.index).split("\n").length;
        stubs.push({ path: f.path, line, kind, text: (rawLines[line - 1] ?? m[0]).trim().slice(0, 120) });
      }
    }
  }
  stubs.sort((a, b) => a.path.localeCompare(b.path) || a.line - b.line);
  const byKind: Record<string, number> = {};
  for (const s of stubs) byKind[s.kind] = (byKind[s.kind] ?? 0) + 1;
  return { stubs, total: stubs.length, byKind };
}

export function rustFilesUnder(dir: string): { path: string; text: string }[] {
  const st = statSync(dir);
  const files: string[] = [];
  if (st.isFile()) files.push(dir);
  else {
    const rec = (d: string): void => {
      for (const e of readdirSync(d, { withFileTypes: true })) {
        const p = join(d, e.name);
        if (e.isDirectory()) rec(p);
        else if (e.isFile() && e.name.endsWith(".rs")) files.push(p);
      }
    };
    rec(dir);
  }
  return files.sort().map((p) => ({ path: p, text: readFileSync(p, "utf8") }));
}

function truncate(text: string, max = 2048): string {
  return text.length <= max ? text : `${text.slice(0, max - 3)}...`;
}

export function formatBucket(bucket: Bucket): string {
  const lines = [`tier=${bucket.tier} corpus=${bucket.corpus} items=${bucket.items.length}`];
  for (const i of bucket.items) {
    lines.push(`${i.kind} ${i.name} methods=${i.methods} hashes=${i.shapeHashesCount} scanMs=${i.scanMs}${i.unsupportedOpcodes.length ? ` unsupported=${i.unsupportedOpcodes.join(",")}` : ""}`);
  }
  return truncate(lines.join("\n"));
}

export function formatDiff(diff: BucketDiff): string {
  const lines: string[] = [];
  for (const r of diff.rows) {
    const md = r.methodsDelta === null ? "?" : `${r.methodsDelta > 0 ? "+" : ""}${r.methodsDelta}`;
    const hd = r.shapeDelta === null ? "?" : `${r.shapeDelta > 0 ? "+" : ""}${r.shapeDelta}`;
    lines.push(`${r.status} ${r.kind} ${r.name} m${md} h${hd}${r.newUnsupported.length ? ` unsupported=${r.newUnsupported.join(",")}` : ""}${r.reasons.length ? ` (${r.reasons.join("; ")})` : ""}`);
  }
  lines.push(`regressions=${diff.regressions.length}`);
  return truncate(lines.join("\n"));
}

const USAGE = "Usage: bun tools/aot-bucket.ts [--tier 0|1|2] [--corpus <dir|file>] [--baseline <json>] [--save-baseline <json>] [--check-stubs <dir>] [--json]";

if (import.meta.main) {
  const args = process.argv.slice(2);
  let tier = 0;
  let corpus: string | undefined;
  let baselinePath: string | undefined;
  let saveBaseline: string | undefined;
  let checkStubsDir: string | undefined;
  let asJson = false;
  const needVal = (flag: string, v: string | undefined): string => {
    if (!v) { console.error(`Missing value for ${flag}\n${USAGE}`); process.exit(2); }
    return v;
  };
  for (let i = 0; i < args.length; i++) {
    const a = args[i];
    if (a === "--json") asJson = true;
    else if (a === "-h" || a === "--help") { console.log(USAGE); process.exit(0); }
    else if (a === "--tier") { const v = needVal(a, args[++i]); if (!["0", "1", "2"].includes(v)) { console.error(`Invalid --tier ${v}\n${USAGE}`); process.exit(2); } tier = Number(v); }
    else if (a === "--corpus") corpus = needVal(a, args[++i]);
    else if (a === "--baseline") baselinePath = needVal(a, args[++i]);
    else if (a === "--save-baseline") saveBaseline = needVal(a, args[++i]);
    else if (a === "--check-stubs") checkStubsDir = needVal(a, args[++i]);
    else { console.error(`Unknown flag: ${a}\n${USAGE}`); process.exit(2); }
  }
  const corpusPath = corpus ?? defaultCorpus(tier);
  if (!existsSync(corpusPath)) { console.error(`${corpusPath}: not found`); process.exit(1); }
  let bucket: Bucket;
  try { bucket = scanBucket(corpusPath, tier); } catch (e) { console.error(`${corpusPath}: ${(e as Error).message}`); process.exit(1); }

  let exitCode = 0;
  let diff: BucketDiff | null = null;
  if (baselinePath) {
    try {
      const baseline = JSON.parse(readFileSync(baselinePath, "utf8")) as BucketLike;
      diff = diffBucket(bucket, baseline);
      if (!diff.ok) exitCode = 1;
    } catch (e) { console.error(`${baselinePath}: ${(e as Error).message}`); process.exit(1); }
  }
  if (saveBaseline) {
    try { writeFileSync(saveBaseline, `${JSON.stringify({ tier: bucket.tier, corpus: bucket.corpus, items: bucket.items }, null, 2)}\n`); }
    catch (e) { console.error(`${saveBaseline}: ${(e as Error).message}`); process.exit(1); }
  }
  let stubReport: StubReport | null = null;
  if (checkStubsDir) {
    try {
      stubReport = scanStubsInRust(rustFilesUnder(checkStubsDir));
      if (stubReport.total > 0) exitCode = 1;
    } catch (e) { console.error(`${checkStubsDir}: ${(e as Error).message}`); process.exit(1); }
  }

  if (asJson) {
    console.log(JSON.stringify({ tier: bucket.tier, corpus: bucket.corpus, items: bucket.items, diff, stubs: stubReport }, null, 2));
  } else {
    console.log(diff ? formatDiff(diff) : formatBucket(bucket));
    if (stubReport) {
      if (stubReport.total > 0) {
        for (const s of stubReport.stubs) console.log(`${s.path}:${s.line} ${s.kind} ${s.text}`);
        const counts = Object.entries(stubReport.byKind).map(([k, v]) => `${k}=${v}`).join(" ");
        console.log(`stubs=${stubReport.total} ${counts}`);
      } else {
        console.log("stubs=0");
      }
    }
  }
  process.exit(exitCode);
}
