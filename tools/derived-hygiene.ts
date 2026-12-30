#!/usr/bin/env bun
// Anti-gaming hygiene check: every non-test `.blood` file carrying `@derived` annotations
// must have at least one production caller outside itself (another non-test `.blood`, `.c`,
// `.java`, or `package.blood` file referencing one of its non-`priv` symbols).
// Prevents uncalled `@derived` stub files from inflating coverage or derived-audit counts.
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { join, relative, resolve } from "node:path";

export interface DerivedHygieneViolation {
  file: string;
  derivedCount: number;
  symbols: string[];
}

export interface DerivedHygieneReport {
  checked: number;
  violations: DerivedHygieneViolation[];
}

const isTestPath = (rel: string): boolean =>
  /(?:^|\/)(?:tests?\/|[^/]*_tests?\.blood$|[^/]*_answers\.blood$)/.test(rel);

const isEntryOrHarness = (rel: string): boolean =>
  /(?:^|\/)(?:main\.blood|bench[^/]*\.blood|probe[^/]*\.blood)$/.test(rel) ||
  /(?:^|\/)(?:oracle|bench)\//.test(rel);

/** Extracts top-level symbol names declared in a Blood source file (including package-visible `priv` items). */
export function extractExportedSymbols(src: string): string[] {
  const syms = new Set<string>();
  for (const line of src.split(/\r?\n/)) {
    const trimmed = line.trim();
    if (trimmed.startsWith("//") || trimmed.startsWith("test ")) continue;
    // Method: `[pub|priv] fn TypeName.method_name(`
    let m = /^(?:(?:pub|priv)\s+)?(?:extern\s+)?fn\s+([A-Z][A-Za-z0-9_]*)\.([a-zA-Z_][A-Za-z0-9_]*)\s*[<(]/.exec(trimmed);
    if (m) {
      syms.add(m[1]!);
      syms.add(m[2]!);
      continue;
    }
    // Function: `[pub|priv] fn name(`
    m = /^(?:(?:pub|priv)\s+)?(?:extern\s+)?fn\s+([a-zA-Z_][A-Za-z0-9_]*)\s*[<(]/.exec(trimmed);
    if (m && m[1] !== "main") {
      syms.add(m[1]!);
      continue;
    }
    // Struct / Enum / Type / Const / Trait / Effect
    m = /^(?:(?:pub|priv)\s+)?(?:struct|enum|type|const|trait|effect)\s+([A-Za-z_][A-Za-z0-9_]*)\b/.exec(trimmed);
    if (m) syms.add(m[1]!);
  }
  return [...syms];
}

function walkFiles(dir: string, exts: string[], out: string[]) {
  if (!existsSync(dir)) return;
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    if (entry.name === ".blood" || entry.name === "target" || entry.name === "node_modules" || entry.name === ".git") continue;
    const full = join(dir, entry.name);
    if (entry.isDirectory()) walkFiles(full, exts, out);
    else if (exts.some((ext) => entry.name.endsWith(ext))) out.push(full);
  }
}

export function scanDerivedHygiene(root: string): DerivedHygieneReport {
  const bloodDirs = readdirSync(root, { withFileTypes: true })
    .filter((d) => d.isDirectory() && d.name.startsWith("blood-"))
    .map((d) => join(root, d.name));

  const bloodFiles: { rel: string; text: string }[] = [];
  const otherCallers: { rel: string; text: string }[] = [];

  for (const dir of bloodDirs) {
    const found: string[] = [];
    walkFiles(dir, [".blood", ".c", ".h"], found);
    for (const full of found) {
      const rel = relative(root, full).replace(/\\/g, "/");
      if (isTestPath(rel)) continue;
      const text = readFileSync(full, "utf8");
      if (rel.endsWith(".blood") && !rel.endsWith("package.blood")) bloodFiles.push({ rel, text });
      else otherCallers.push({ rel, text });
    }
  }
  // Include Java drop-in sources (JNI-exported Blood symbols) and truth-pack Blood harnesses as callers.
  const extraCallers: string[] = [];
  walkFiles(join(root, "agent/src"), [".java"], extraCallers);
  walkFiles(join(root, "truth-pack"), [".blood"], extraCallers);
  for (const full of extraCallers) {
    otherCallers.push({ rel: relative(root, full).replace(/\\/g, "/"), text: readFileSync(full, "utf8") });
  }

  // Pre-tokenize every non-test file into a Set of identifiers for O(1) lookup.
  const tokenSets = new Map<string, Set<string>>();
  for (const f of [...bloodFiles, ...otherCallers]) {
    const toks = new Set<string>();
    for (const m of f.text.matchAll(/\b[A-Za-z_][A-Za-z0-9_]*\b/g)) toks.add(m[0]);
    tokenSets.set(f.rel, toks);
  }

  let checked = 0;
  const violations: DerivedHygieneViolation[] = [];

  for (const f of bloodFiles) {
    if (isEntryOrHarness(f.rel)) continue;
    const derivedMatches = f.text.match(/@derived\b/g);
    if (!derivedMatches || derivedMatches.length === 0) continue;
    checked++;
    const symbols = extractExportedSymbols(f.text);
    if (symbols.length === 0) continue;

    let hasCaller = false;
    for (const [otherRel, toks] of tokenSets) {
      if (otherRel === f.rel) continue;
      if (symbols.some((sym) => toks.has(sym))) {
        hasCaller = true;
        break;
      }
    }
    if (!hasCaller) {
      violations.push({ file: f.rel, derivedCount: derivedMatches.length, symbols });
    }
  }

  return { checked, violations };
}

if (import.meta.main) {
  const root = resolve(import.meta.dir, "..");
  const report = scanDerivedHygiene(root);
  if (report.violations.length > 0) {
    console.error(`derived-hygiene: FAIL (${report.violations.length} @derived file(s) have 0 production callers):`);
    for (const v of report.violations) {
      console.error(`  ${v.file} (${v.derivedCount} @derived, ${v.symbols.length} symbols, 0 prod callers)`);
    }
    process.exit(1);
  }
  console.log(`derived-hygiene: ok (${report.checked} @derived files checked, 0 dead stubs)`);
}
