// Pure helpers for dropin-smoke: types, CLI arg parsing, dir snapshot/diff, doctor parsing, table formatting.
import { closeSync, lstatSync, openSync, readdirSync, readSync } from "node:fs";
import { basename, dirname, join, relative, resolve } from "node:path";
export type SmokeLoader = "vanilla" | "neoforge" | "fabric";
export type SmokeProtocol = 767 | 763 | 340;

export type DropInSmokeConfig = {
  packs: string[];
  world?: string;
  loader: SmokeLoader;
  protocol?: SmokeProtocol;
  fml?: boolean;
  fml3?: boolean;
  testDim?: string;
  liveTick?: boolean;
  clients: number;
  aotLimit: number;
  command: string;
  binary?: string;
  cacheDir?: string;
  jsonPath?: string;
  help: boolean;
  timeoutMs?: number;
};

export type SnapshotEntry = {
  size: number;
  mtimeMs: number;
  sha256: string;
};

export type DirSnapshot = Map<string, SnapshotEntry>;

export type DirDiff = {
  added: string[];
  removed: string[];
  modified: string[];
  clean: boolean;
};

export type DoctorMetrics = {
  mods: number | null;
  plugins: number | null;
  activeFamilies: string | null;
  superseded: number | null;
  yielded: number | null;
  suppressedMixins: number | null;
  verdict: string | null;
};

export type SmokeRow = {
  pack: string;
  packLabel: string;
  loader: SmokeLoader;
  protocol?: SmokeProtocol;
  fml?: boolean;
  fmlMods?: number | null;
  fml3?: boolean;
  fml3Mods?: number | null;
  testDim?: string;
  dimOk?: boolean;
  dimName?: string;
  liveTick?: boolean;
  doctor: DoctorMetrics;
  doctorOk: boolean;
  probeOk: boolean;
  probeMs: number;
  moveOk: boolean;
  chestOk: boolean;
  cmdOk: boolean;
  readOnlyClean: boolean;
  diff: DirDiff;
  status: "PASS" | "FAIL";
  port?: number;
  error?: string;
};

export type DropInSmokeResult = {
  ok: boolean;
  binary: string;
  elapsedMs: number;
  rows: SmokeRow[];
};

export class ArgError extends Error {
  readonly exitCode = 2;
}

export const USAGE =
  "Usage: bun tools/dropin-smoke.ts --pack <dir> [--pack <dir>...] [--world <dir>] [--protocol <767|763|340>] [--fml] [--fml3] [--loader vanilla|neoforge|fabric] [--clients <n>] [--aot-limit <n>] [--test-dim <name>] [--live-tick] [--command <cmd>] [--binary <path>] [--cache-dir <dir>] [--json <path>] [--help]";

const VALID_LOADERS = new Set<SmokeLoader>(["vanilla", "neoforge", "fabric"]);
const TABLE_HEADER = "pack | proto | doctor | probe_ms | dim | read_only | status";

function parseNonNegInt(raw: string, flag: string, min: number): number {
  if (!/^\d+$/.test(raw)) throw new ArgError(`${flag} expects an integer >= ${min}, got: ${raw}`);
  const n = Number(raw);
  if (!Number.isSafeInteger(n) || n < min) {
    throw new ArgError(`${flag} expects an integer >= ${min}, got: ${raw}`);
  }
  return n;
}

export function parseDropInSmokeArgs(argv: string[]): DropInSmokeConfig {
  const config: DropInSmokeConfig = {
    packs: [],
    loader: "neoforge",
    protocol: 767,
    fml: false,
    fml3: false,
    liveTick: false,
    clients: 2,
    aotLimit: 2,
    command: "/tps",
    help: false,
  };

  const needValue = (flag: string, i: number): [string, number] => {
    const next = argv[i + 1];
    if (next === undefined) throw new ArgError(`${flag} requires a value`);
    return [next, i + 1];
  };

  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--help" || a === "-h") {
      config.help = true;
    } else if (a === "--pack") {
      const [v, ni] = needValue(a, i);
      i = ni;
      if (!v.trim()) throw new ArgError("--pack requires a non-empty directory");
      config.packs.push(v);
    } else if (a === "--world") {
      const [v, ni] = needValue(a, i);
      i = ni;
      if (!v.trim()) throw new ArgError("--world requires a non-empty directory");
      config.world = v;
    } else if (a === "--protocol") {
      const [v, ni] = needValue(a, i);
      i = ni;
      if (!/^\d+$/.test(v) || (Number(v) !== 767 && Number(v) !== 763 && Number(v) !== 340)) {
        throw new ArgError(`--protocol must be 767|763|340, got: ${v}`);
      }
      config.protocol = Number(v) as SmokeProtocol;
    } else if (a === "--fml") {
      config.fml = true;
    } else if (a === "--fml3") {
      config.fml3 = true;
    } else if (a === "--test-dim") {
      const [v, ni] = needValue(a, i);
      i = ni;
      if (!v.trim()) throw new ArgError("--test-dim requires a non-empty dimension name");
      config.testDim = v.trim();
    } else if (a === "--live-tick") {
      config.liveTick = true;
    } else if (a === "--loader") {
      const [v, ni] = needValue(a, i);
      i = ni;
      if (!VALID_LOADERS.has(v as SmokeLoader)) {
        throw new ArgError(`--loader must be vanilla|neoforge|fabric, got: ${v}`);
      }
      config.loader = v as SmokeLoader;
    } else if (a === "--clients") {
      const [v, ni] = needValue(a, i);
      i = ni;
      config.clients = parseNonNegInt(v, a, 1);
    } else if (a === "--aot-limit") {
      const [v, ni] = needValue(a, i);
      i = ni;
      config.aotLimit = parseNonNegInt(v, a, 0);
    } else if (a === "--command") {
      const [v, ni] = needValue(a, i);
      i = ni;
      if (!v.trim()) throw new ArgError("--command requires a non-empty command");
      config.command = v;
    } else if (a === "--binary") {
      const [v, ni] = needValue(a, i);
      i = ni;
      if (!v.trim()) throw new ArgError("--binary requires a non-empty path");
      config.binary = v;
    } else if (a === "--cache-dir") {
      const [v, ni] = needValue(a, i);
      i = ni;
      if (!v.trim()) throw new ArgError("--cache-dir requires a non-empty path");
      config.cacheDir = v;
    } else if (a === "--json") {
      const [v, ni] = needValue(a, i);
      i = ni;
      if (!v.trim()) throw new ArgError("--json requires a non-empty path");
      config.jsonPath = v;
    } else if (a.startsWith("-")) {
      throw new ArgError(`unknown flag: ${a}`);
    } else {
      throw new ArgError(`unexpected positional argument: ${a}`);
    }
  }

  if (!config.help) {
    if (config.packs.length === 0) {
      throw new ArgError("at least one --pack <dir> is required");
    }
    if (config.world !== undefined && config.packs.length > 1) {
      throw new ArgError("--world is only supported with a single --pack");
    }
  }
  return config;
}

/** Recursively snapshots regular files inside `dir`, skipping symlinks safely. */
export function snapshotDirTree(dir: string): DirSnapshot {
  const root = resolve(dir);
  let rootStat;
  try {
    rootStat = lstatSync(root);
  } catch {
    throw new Error(`pack directory does not exist: ${dir}`);
  }
  if (!rootStat.isDirectory()) {
    throw new Error(`pack path is not a directory: ${dir}`);
  }

  const out: DirSnapshot = new Map();
  const buffer = Buffer.allocUnsafe(256 * 1024);
  function digest(file: string): string {
    const hash = new Bun.CryptoHasher("sha256");
    const fd = openSync(file, "r");
    try {
      for (;;) {
        const n = readSync(fd, buffer, 0, buffer.length, null);
        if (!n) return hash.digest("hex");
        hash.update(buffer.subarray(0, n));
      }
    } finally {
      closeSync(fd);
    }
  }
  const walk = (cur: string): void => {
    const entries = readdirSync(cur, { withFileTypes: true }).sort((a, b) =>
      a.name < b.name ? -1 : a.name > b.name ? 1 : 0,
    );
    for (const entry of entries) {
      if (entry.isSymbolicLink()) continue;
      const full = join(cur, entry.name);
      const st = lstatSync(full);
      if (st.isSymbolicLink()) continue;
      if (st.isDirectory()) {
        walk(full);
      } else if (st.isFile()) {
        const rel = relative(root, full).replaceAll("\\", "/");
        out.set(rel, { size: st.size, mtimeMs: st.mtimeMs, sha256: digest(full) });
      }
    }
  };
  walk(root);
  return out;
}

/** Compares two directory snapshots and reports any added, removed, or modified files. */
export function diffDirSnapshots(before: DirSnapshot, after: DirSnapshot): DirDiff {
  const added: string[] = [];
  const removed: string[] = [];
  const modified: string[] = [];

  for (const [key, b] of before) {
    const a = after.get(key);
    if (!a) {
      removed.push(key);
    } else if (a.size !== b.size || a.mtimeMs !== b.mtimeMs || a.sha256 !== b.sha256) {
      modified.push(key);
    }
  }
  for (const key of after.keys()) {
    if (!before.has(key)) added.push(key);
  }

  added.sort();
  removed.sort();
  modified.sort();
  return {
    added,
    removed,
    modified,
    clean: added.length === 0 && removed.length === 0 && modified.length === 0,
  };
}

function matchInt(text: string, patterns: RegExp[]): number | null {
  for (const re of patterns) {
    const m = text.match(re);
    if (m) {
      const n = Number(m[1]);
      if (Number.isFinite(n)) return n;
    }
  }
  return null;
}

/** Extracts doctor metrics from `mchyper-server --doctor` stdout. */
export function parseDoctorOutput(stdout: string): DoctorMetrics {
  const activeMatch = stdout.match(/\bactive_families=([^\s]+)/);
  const verdictMatch = stdout.match(/\bverdict=([^\s]+)/);
  return {
    mods: matchInt(stdout, [/\bmods=(\d+)/, /\bjars=(\d+)/]),
    plugins: matchInt(stdout, [/\bplugins=(\d+)/]),
    activeFamilies: activeMatch ? activeMatch[1] : null,
    superseded: matchInt(stdout, [/\bsuperseded=(\d+)/]),
    yielded: matchInt(stdout, [/\byielded=(\d+)/]),
    suppressedMixins: matchInt(stdout, [/\bsuppressed_mixins=(\d+)/]),
    verdict: verdictMatch ? verdictMatch[1] : null,
  };
}

/** Fail-closed doctor verdict: exit 0 AND a parsed active_families count greater than zero. */
export function doctorCheckPassed(exitCode: number, doctor: DoctorMetrics): boolean {
  if (exitCode !== 0 || doctor.activeFamilies === null) return false;
  const active = Number.parseInt(doctor.activeFamilies, 10);
  return Number.isFinite(active) && active > 0;
}

/** Derives a pack display label; if basename is "server", uses its parent folder name. */
export function derivePackLabel(packDir: string): string {
  const cleaned = packDir.replace(/[\\/]+$/, "") || packDir;
  const resolved = resolve(cleaned);
  const base = basename(resolved) || resolved;
  if (base.toLowerCase() === "server") {
    const parent = dirname(resolved);
    const parentBase = basename(parent);
    if (parent && parent !== resolved && parentBase) {
      return parentBase;
    }
  }
  return base;
}

function truncateLabel(label: string): string {
  return label.length > 24 ? `${label.slice(0, 21)}...` : label;
}

function formatDimCell(r: SmokeRow): string {
  if (r.dimOk === true) return r.dimName || r.testDim || "OK";
  if (r.dimOk === false) return r.testDim ? `${r.testDim}:FAIL` : "FAIL";
  return r.testDim ?? "-";
}

function formatProtoCell(r: SmokeRow): string {
  const proto = r.protocol ?? 767;
  if (proto === 763) return `${proto}/${r.fml3 ? "fml3" : "vanilla"}`;
  if (proto === 340) return `${proto}/${r.fml ? "fml" : r.loader}`;
  return `${proto}/${r.loader}`;
}

/** Formats a compact <=2 KB aligned summary table. */
export function formatSmokeTable(rows: SmokeRow[]): string {
  const headers = ["pack", "proto", "doctor", "probe_ms", "dim", "read_only", "status"];
  const body = rows.map((r) => [
    truncateLabel(r.packLabel || derivePackLabel(r.pack)),
    formatProtoCell(r),
    r.doctorOk
      ? r.doctor.activeFamilies
        ? `OK(${r.doctor.activeFamilies})`
        : "OK"
      : "FAIL",
    r.probeMs > 0 ? `${r.probeMs}ms` : r.probeOk ? "0ms" : "-",
    formatDimCell(r),
    r.readOnlyClean ? "CLEAN" : "DIRTY",
    r.status,
  ]);

  const render = (subset: string[][], omitted: number): string => {
    const widths = headers.map((h, col) =>
      Math.max(h.length, ...subset.map((r) => r[col].length)),
    );
    const fmtRow = (cells: string[]) =>
      cells.map((c, i) => c.padEnd(widths[i])).join(" | ");
    const lines = [fmtRow(headers), widths.map((w) => "-".repeat(w)).join("-|-"), ...subset.map(fmtRow)];
    if (omitted > 0) lines.push(`... (${omitted} more rows omitted)`);
    return lines.join("\n");
  };

  if (rows.length === 0) return TABLE_HEADER;
  let out = render(body, 0);
  if (Buffer.byteLength(out, "utf8") <= 2048) return out;
  for (let keep = body.length - 1; keep >= 1; keep--) {
    out = render(body.slice(0, keep), body.length - keep);
    if (Buffer.byteLength(out, "utf8") <= 2048) return out;
  }
  return out.slice(0, 2048);
}
