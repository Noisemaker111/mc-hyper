#!/usr/bin/env bun
// <1s, $0 multi-pack compatibility matrix auditor: run the prebuilt
// pack_doctor example once per target directory and print one crisp
// matrix row per pack.
//   bun tools/pack-matrix.ts [--dir <label=path>]... [--scan-root <path>]... [--out <receipt.json>] [--limit <n>] [--min-jars <n>] [--filter <substr>]... [--sort-by-jars] [--help]
// Targets come only from flags (no hardcoded pack, mod or game names):
// --dir labels are caller supplied; --scan-root recursively finds the
// shallow directories that directly contain mods/, plugins/ or *.jar
// files. Unknown flags and missing target directories exit 2.
import { existsSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import { ROOT } from "./lib/machine.ts";

export type MatrixTarget = { label: string; path: string; jars?: number };

export type PackMatrixOpts = {
  dirs: MatrixTarget[];
  scanRoots: string[];
  out?: string;
  limit?: number;
  minJars: number;
  filters: string[];
  sortByJars: boolean;
  help: boolean;
};

export type DiscoverOpts = {
  minJars?: number;
  filters?: string[];
  sortByJars?: boolean;
};

export type MatrixRow = {
  label: string;
  path: string;
  era: string;
  loader: string;
  jars: number;
  mixins: number;
  verdict: string;
  active: string;
  yielded: string;
  superseded: string;
  suppressedMixins: number;
  activeYielded: string;
  activeSuperseded: string;
  elapsedMs: number;
};

/** Argument error: the CLI exits 2 on these. */
export class ArgError extends Error {
  readonly exitCode = 2;
}

export const USAGE =
  "Usage: bun tools/pack-matrix.ts [--dir <label=path>] [--scan-root <path>] [--out <receipt.json>] [--limit <n>] [--min-jars <n>] [--filter <substr>] [--sort-by-jars] [--help]";

export function parseArgs(argv: string[]): PackMatrixOpts {
  const opts: PackMatrixOpts = { dirs: [], scanRoots: [], minJars: 1, filters: [], sortByJars: false, help: false };
  const needVal = (flag: string, value: string | undefined): string => {
    if (!value || value.startsWith("--")) throw new ArgError(`Missing value for ${flag}\n${USAGE}`);
    return value;
  };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--help" || a === "-h") opts.help = true;
    else if (a === "--dir") {
      const v = needVal(a, argv[++i]);
      const eq = v.indexOf("=");
      if (eq <= 0 || eq === v.length - 1) throw new ArgError(`--dir expects <label=path>, got: ${v}\n${USAGE}`);
      opts.dirs.push({ label: v.slice(0, eq), path: v.slice(eq + 1) });
    } else if (a === "--scan-root") opts.scanRoots.push(needVal(a, argv[++i]));
    else if (a === "--out") opts.out = needVal(a, argv[++i]);
    else if (a === "--limit" || a === "--min-jars") {
      const v = needVal(a, argv[++i]);
      const n = Number(v);
      if (!Number.isInteger(n) || n <= 0) throw new ArgError(`${a} expects a positive integer, got: ${v}\n${USAGE}`);
      if (a === "--limit") opts.limit = n;
      else opts.minJars = n;
    } else if (a === "--filter") opts.filters.push(needVal(a, argv[++i]));
    else if (a === "--sort-by-jars") opts.sortByJars = true;
    else if (a.startsWith("-")) throw new ArgError(`Unknown flag: ${a}\n${USAGE}`);
    else throw new ArgError(`Unexpected argument: ${a}\n${USAGE}`);
  }
  return opts;
}

const GENERIC_BASENAMES = new Set(["server", "mods", "plugins"]);

/** Generic basenames take the parent directory name as their label. */
export function smartLabel(dir: string): string {
  const base = basename(dir);
  if (GENERIC_BASENAMES.has(base)) {
    const parent = basename(dirname(dir));
    if (parent && parent !== "." && parent !== "/") return parent;
  }
  return base;
}

/** Shallow jar count: jars directly in dir plus in its mods/ or plugins/. */
export function countShallowJars(dir: string): number {
  const countIn = (d: string): number => {
    try {
      return readdirSync(d).filter((name) => name.toLowerCase().endsWith(".jar")).length;
    } catch {
      return 0;
    }
  };
  let total = countIn(dir);
  for (const sub of ["mods", "plugins"]) {
    const child = join(dir, sub);
    try {
      if (statSync(child).isDirectory()) total += countIn(child);
    } catch {
      // absent subdirectories contribute zero
    }
  }
  return total;
}

/** Every filter must match (case-insensitive substring of label or path). */
export function matchesFilters(target: MatrixTarget, filters: string[]): boolean {
  const haystack = `${target.label} ${target.path}`.toLowerCase();
  return filters.every((f) => haystack.includes(f.toLowerCase()));
}

function qualifies(dir: string): boolean {
  let entries: string[];
  try {
    entries = readdirSync(dir);
  } catch {
    return false;
  }
  return entries.some((name) => {
    if (name === "mods" || name === "plugins") {
      try {
        return statSync(join(dir, name)).isDirectory();
      } catch {
        return false;
      }
    }
    return name.toLowerCase().endsWith(".jar");
  });
}

/**
 * Nested pack child: a `server/` directory holding mods/, plugins/ or a
 * server.properties file. When present it is preferred over the parent,
 * even if the parent carries a loose jar at its root.
 */
export function nestedServerChild(dir: string): string | null {
  const child = join(dir, "server");
  try {
    if (!statSync(child).isDirectory()) return null;
  } catch {
    return null;
  }
  const hasChildDir = (name: string): boolean => {
    try {
      return statSync(join(child, name)).isDirectory();
    } catch {
      return false;
    }
  };
  if (hasChildDir("mods") || hasChildDir("plugins") || existsSync(join(child, "server.properties"))) return child;
  return null;
}

/**
 * Recursively finds audit targets under each scan root (depth <= 3):
 * a directory qualifies when it directly contains mods/, plugins/ or
 * a *.jar file; qualifying directories are recorded and not descended
 * into, unless their shallow jar count is below `minJars`, in which
 * case the search continues inside them for a larger nested pack.
 * A nested `server/` pack child is preferred over its parent. Missing
 * roots are an ArgError (exit 2). Deterministic order: alphabetical
 * by label/path, or by descending jar count with `sortByJars`.
 */
export function discoverDirs(roots: string[], opts: DiscoverOpts = {}): MatrixTarget[] {
  const minJars = opts.minJars ?? 1;
  const filters = opts.filters ?? [];
  const found: MatrixTarget[] = [];
  const seen = new Set<string>();
  const visit = (dir: string, depth: number): void => {
    const nested = nestedServerChild(dir);
    if (nested) {
      if (depth < 3) visit(nested, depth + 1);
      return;
    }
    if (qualifies(dir)) {
      const jars = countShallowJars(dir);
      if (jars >= minJars) {
        if (!seen.has(dir)) {
          seen.add(dir);
          found.push({ label: smartLabel(dir), path: dir, jars });
        }
        return;
      }
      if (depth >= 3) return;
    }
    if (depth >= 3) return;
    let entries: string[];
    try {
      entries = readdirSync(dir);
    } catch {
      return;
    }
    for (const name of [...entries].sort()) {
      const child = join(dir, name);
      try {
        if (statSync(child).isDirectory()) visit(child, depth + 1);
      } catch {
        // unreadable entries are skipped; the root check names real problems
      }
    }
  };
  for (const root of roots) {
    if (!existsSync(root) || !statSync(root).isDirectory()) {
      throw new ArgError(`scan root not found or not a directory: ${root}`);
    }
    visit(root, 0);
  }
  const filtered = filters.length ? found.filter((t) => matchesFilters(t, filters)) : found;
  return sortTargets(filtered, opts.sortByJars ?? false);
}

export function sortTargets(targets: MatrixTarget[], sortByJars = false): MatrixTarget[] {
  return [...targets].sort((a, b) =>
    sortByJars
      ? (b.jars ?? 0) - (a.jars ?? 0) || a.label.localeCompare(b.label) || a.path.localeCompare(b.path)
      : a.label.localeCompare(b.label) || a.path.localeCompare(b.path),
  );
}

/** Display status: superseded form wins, otherwise the legacy active/yielded form. */
export function activeStatus(active: string, yielded: string, superseded?: string): string {
  return superseded === undefined ? `${active}/${yielded}` : `${active} (sup=${superseded})`;
}

/** Parses one `pack_doctor loader=... mc=... ...` line into a matrix row. */
export function parsePackDoctorLine(label: string, line: string): MatrixRow | null {
  if (!line.trimStart().startsWith("pack_doctor")) return null;
  const kv = new Map<string, string>();
  for (const token of line.trim().split(/\s+/)) {
    const eq = token.indexOf("=");
    if (eq > 0) kv.set(token.slice(0, eq), token.slice(eq + 1));
  }
  const loader = kv.get("loader") ?? "";
  const era = kv.get("mc") ?? "";
  if (!loader || !era) return null;
  const num = (key: string): number => {
    const n = Number(kv.get(key) ?? "0");
    return Number.isFinite(n) ? n : 0;
  };
  const active = kv.get("active_families") ?? "-";
  const yielded = kv.get("yielded") ?? "-";
  const supersededRaw = kv.get("superseded");
  const status = activeStatus(active, yielded, supersededRaw);
  return {
    label,
    path: "",
    era,
    loader,
    jars: num("mods") + num("plugins"),
    mixins: num("mixin_configs"),
    verdict: kv.get("verdict") ?? "unknown",
    active,
    yielded,
    superseded: supersededRaw ?? "-",
    suppressedMixins: num("suppressed_mixins"),
    activeYielded: `${active}/${yielded}`,
    activeSuperseded: status,
    elapsedMs: num("elapsed_ms"),
  };
}

export function sortRows(rows: MatrixRow[], sortByJars = false): MatrixRow[] {
  return [...rows].sort((a, b) =>
    sortByJars
      ? b.jars - a.jars || a.label.localeCompare(b.label) || a.path.localeCompare(b.path)
      : a.label.localeCompare(b.label) || a.path.localeCompare(b.path),
  );
}

const COLUMNS = ["label", "era", "loader", "jars", "mixins", "verdict", "active_superseded", "elapsed_ms"] as const;

function truncate(text: string, max = 2048): string {
  return text.length <= max ? text : `${text.slice(0, max - 3)}...`;
}

/** Crisp <=2 KB matrix table: header plus one row per target. */
export function formatMatrix(rows: MatrixRow[], sortByJars = false): string {
  const lines = [COLUMNS.join(" | ")];
  for (const r of sortRows(rows, sortByJars)) {
    lines.push(
      [r.label, r.era, r.loader, r.jars, r.mixins, r.verdict, r.activeSuperseded, r.elapsedMs].join(" | "),
    );
  }
  return truncate(lines.join("\n"));
}

/** Deterministic JSON receipt (rows in matrix order). */
export function buildReceipt(rows: MatrixRow[], sortByJars = false): { rows: MatrixRow[] } {
  return { rows: sortRows(rows, sortByJars) };
}

export function packDoctorBinary(): string {
  return process.env.PACK_MATRIX_PACK_DOCTOR ?? join(ROOT, "target", "release", "examples", "pack_doctor");
}

/** Builds the pack_doctor example once (release), so auditing many packs stays fast. */
export function ensurePackDoctor(): string {
  const binary = packDoctorBinary();
  const result = Bun.spawnSync(["cargo", "build", "--release", "-p", "mchyper-mmt", "--example", "pack_doctor"], {
    cwd: ROOT,
    stdout: "ignore",
    stderr: "ignore",
  });
  if (result.exitCode !== 0) throw new Error("cargo build --release -p mchyper-mmt --example pack_doctor failed");
  return binary;
}

/** Runs pack_doctor on one target and turns its line into a matrix row. */
export function auditTarget(target: MatrixTarget, binary: string): MatrixRow {
  const started = performance.now();
  const result = Bun.spawnSync([binary, target.path], { stdout: "pipe", stderr: "pipe" });
  const elapsed = Math.round(performance.now() - started);
  const line = result.stdout.toString().split("\n").find((l) => l.startsWith("pack_doctor")) ?? "";
  const row = parsePackDoctorLine(target.label, line);
  if (row && result.exitCode === 0) return { ...row, path: target.path };
  const active = row?.active ?? "-";
  const yielded = row?.yielded ?? "-";
  return {
    label: target.label,
    path: target.path,
    era: row?.era ?? "-",
    loader: row?.loader ?? "-",
    jars: row?.jars ?? 0,
    mixins: row?.mixins ?? 0,
    verdict: "error",
    active,
    yielded,
    superseded: row?.superseded ?? "-",
    suppressedMixins: row?.suppressedMixins ?? 0,
    activeYielded: `${active}/${yielded}`,
    activeSuperseded: row?.activeSuperseded ?? activeStatus(active, yielded),
    elapsedMs: row?.elapsedMs ?? elapsed,
  };
}

/** Resolves --dir/--scan-root targets (filtered, sorted, limited). Missing dirs are exit 2. */
export function resolveTargets(opts: PackMatrixOpts): MatrixTarget[] {
  for (const dir of opts.dirs) {
    if (!existsSync(dir.path) || !statSync(dir.path).isDirectory()) {
      throw new ArgError(`target directory not found: ${dir.path}`);
    }
  }
  const explicit = opts.dirs.map((d) => ({ ...d, jars: d.jars ?? countShallowJars(d.path) }));
  const discovered = discoverDirs(opts.scanRoots, {
    minJars: opts.minJars,
    filters: opts.filters,
    sortByJars: opts.sortByJars,
  });
  const combined = [...explicit, ...discovered].filter((t) => matchesFilters(t, opts.filters));
  const deduped = [...new Map(combined.map((t) => [t.path, t])).values()];
  const sorted = sortTargets(deduped, opts.sortByJars);
  return opts.limit === undefined ? sorted : sorted.slice(0, opts.limit);
}

if (import.meta.main) {
  let opts: PackMatrixOpts;
  try {
    opts = parseArgs(process.argv.slice(2));
  } catch (e) {
    console.error((e as Error).message);
    process.exit(2);
  }
  if (opts.help) {
    console.log(USAGE);
    process.exit(0);
  }
  if (!opts.dirs.length && !opts.scanRoots.length) {
    console.error(`No targets: pass --dir or --scan-root\n${USAGE}`);
    process.exit(2);
  }
  let targets: MatrixTarget[];
  try {
    targets = resolveTargets(opts);
  } catch (e) {
    console.error((e as Error).message);
    process.exit(2);
  }
  let binary: string;
  try {
    binary = ensurePackDoctor();
  } catch (e) {
    console.error((e as Error).message);
    process.exit(1);
  }
  const rows = targets.map((t) => auditTarget(t, binary));
  if (opts.out) {
    try {
      writeFileSync(opts.out, `${JSON.stringify(buildReceipt(rows, opts.sortByJars), null, 2)}\n`);
    } catch (e) {
      console.error(`${opts.out}: ${(e as Error).message}`);
      process.exit(1);
    }
  }
  console.log(formatMatrix(rows, opts.sortByJars));
}
