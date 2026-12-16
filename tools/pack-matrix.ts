#!/usr/bin/env bun
// <1s, $0 multi-pack compatibility matrix auditor: run the prebuilt
// pack_doctor example once per target directory and print one crisp
// matrix row per pack.
//   bun tools/pack-matrix.ts [--dir <label=path>]... [--scan-root <path>]... [--out <receipt.json>] [--limit <n>] [--help]
// Targets come only from flags (no hardcoded pack, mod or game names):
// --dir labels are caller supplied; --scan-root recursively finds the
// shallow directories that directly contain mods/, plugins/ or *.jar
// files. Unknown flags and missing target directories exit 2.
import { existsSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";
import { ROOT } from "./lib/machine.ts";

export type MatrixTarget = { label: string; path: string };

export type PackMatrixOpts = {
  dirs: MatrixTarget[];
  scanRoots: string[];
  out?: string;
  limit?: number;
  help: boolean;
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
  activeYielded: string;
  elapsedMs: number;
};

/** Argument error: the CLI exits 2 on these. */
export class ArgError extends Error {
  readonly exitCode = 2;
}

export const USAGE =
  "Usage: bun tools/pack-matrix.ts [--dir <label=path>] [--scan-root <path>] [--out <receipt.json>] [--limit <n>] [--help]";

export function parseArgs(argv: string[]): PackMatrixOpts {
  const opts: PackMatrixOpts = { dirs: [], scanRoots: [], help: false };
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
    else if (a === "--limit") {
      const v = needVal(a, argv[++i]);
      const n = Number(v);
      if (!Number.isInteger(n) || n <= 0) throw new ArgError(`--limit expects a positive integer, got: ${v}\n${USAGE}`);
      opts.limit = n;
    } else if (a.startsWith("-")) throw new ArgError(`Unknown flag: ${a}\n${USAGE}`);
    else throw new ArgError(`Unexpected argument: ${a}\n${USAGE}`);
  }
  return opts;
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
 * Recursively finds audit targets under each scan root (depth <= 3):
 * a directory qualifies when it directly contains mods/, plugins/ or
 * a *.jar file; qualifying directories are recorded and not descended
 * into. Missing roots are an ArgError (exit 2). Deterministic order:
 * sorted by label, then path.
 */
export function discoverDirs(roots: string[]): MatrixTarget[] {
  const found: MatrixTarget[] = [];
  const seen = new Set<string>();
  const visit = (dir: string, depth: number): void => {
    if (qualifies(dir)) {
      if (!seen.has(dir)) {
        seen.add(dir);
        found.push({ label: basename(dir), path: dir });
      }
      return;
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
  return found.sort((a, b) => a.label.localeCompare(b.label) || a.path.localeCompare(b.path));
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
    activeYielded: `${active}/${yielded}`,
    elapsedMs: num("elapsed_ms"),
  };
}

export function sortRows(rows: MatrixRow[]): MatrixRow[] {
  return [...rows].sort((a, b) => a.label.localeCompare(b.label) || a.path.localeCompare(b.path));
}

const COLUMNS = ["label", "era", "loader", "jars", "mixins", "verdict", "active_yielded", "elapsed_ms"] as const;

function truncate(text: string, max = 2048): string {
  return text.length <= max ? text : `${text.slice(0, max - 3)}...`;
}

/** Crisp <=2 KB matrix table: header plus one row per target. */
export function formatMatrix(rows: MatrixRow[]): string {
  const lines = [COLUMNS.join(" | ")];
  for (const r of sortRows(rows)) {
    lines.push(
      [r.label, r.era, r.loader, r.jars, r.mixins, r.verdict, r.activeYielded, r.elapsedMs].join(" | "),
    );
  }
  return truncate(lines.join("\n"));
}

/** Deterministic JSON receipt (rows in matrix order). */
export function buildReceipt(rows: MatrixRow[]): { rows: MatrixRow[] } {
  return { rows: sortRows(rows) };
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
  return {
    label: target.label,
    path: target.path,
    era: row?.era ?? "-",
    loader: row?.loader ?? "-",
    jars: row?.jars ?? 0,
    mixins: row?.mixins ?? 0,
    verdict: "error",
    active: row?.active ?? "-",
    yielded: row?.yielded ?? "-",
    activeYielded: `${row?.active ?? "-"}/${row?.yielded ?? "-"}`,
    elapsedMs: row?.elapsedMs ?? elapsed,
  };
}

/** Resolves --dir/--scan-root targets (sorted, limited). Missing dirs are exit 2. */
export function resolveTargets(opts: PackMatrixOpts): MatrixTarget[] {
  for (const dir of opts.dirs) {
    if (!existsSync(dir.path) || !statSync(dir.path).isDirectory()) {
      throw new ArgError(`target directory not found: ${dir.path}`);
    }
  }
  const targets = [...opts.dirs, ...discoverDirs(opts.scanRoots)].sort(
    (a, b) => a.label.localeCompare(b.label) || a.path.localeCompare(b.path),
  );
  return opts.limit === undefined ? targets : targets.slice(0, opts.limit);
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
      writeFileSync(opts.out, `${JSON.stringify(buildReceipt(rows), null, 2)}\n`);
    } catch (e) {
      console.error(`${opts.out}: ${(e as Error).message}`);
      process.exit(1);
    }
  }
  console.log(formatMatrix(rows));
}
