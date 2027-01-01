// Command: bun tools/parity-diff.ts <expected.json> <actual.json> [--eps <num>] [--json]
// First-divergence parity diff for mchyper-trace-v1 traces: reports only the first diverging tick and field (<=1 KB
// stdout), names the owning Rust crate, and carries the anti-Goodharting golden guard (--check-guard) plus a
// planted-bug check (--negative-control). Pure offline work: no JVM, no server, well under a second.
import { readFileSync } from "node:fs";
import { which } from "./lib/machine.ts";

export const TRACE_SCHEMA = "mchyper-trace-v1";
export const DEFAULT_EPS = 1e-6;

export interface TraceTolerance {
  posEps?: number;
  velEps?: number;
}

export interface TraceTick {
  tick: number;
  blocks?: unknown;
  entities?: unknown;
  packets?: unknown;
  rngDraws?: unknown;
  [field: string]: unknown;
}

export interface Trace {
  schema?: string;
  tolerance?: TraceTolerance;
  ticks?: TraceTick[];
  meta?: unknown;
  [field: string]: unknown;
}

export interface DiffOptions {
  eps?: number;
  posEps?: number;
  velEps?: number;
  tolerance?: TraceTolerance;
}

export interface DiffResult {
  same: boolean;
  status: "SAME" | "DIVERGED";
  tick: number | null;
  divergingTick: number | null;
  field: string | null;
  path: string | null;
  expected: unknown;
  actual: unknown;
  delta?: number;
  crate: string | null;
  crateHint: string | null;
  hint: string | null;
  ticksCompared: number;
  message: string;
}

export interface GoldenGuardResult {
  ok: boolean;
  violated: boolean;
  goldenFiles: string[];
  golden: string[];
  implementationFiles: string[];
  implementation: string[];
  message: string;
}

interface Divergence {
  field: string;
  expected: unknown;
  actual: unknown;
  delta?: number;
}

type EpsKind = "pos" | "vel" | "exact";
interface ResolvedEps {
  posEps: number;
  velEps: number;
}

const isRecord = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);
const cmpStr = (a: string, b: string) => (a < b ? -1 : a > b ? 1 : 0);
const sortedKeys = (o: Record<string, unknown>) => Object.keys(o).sort(cmpStr);
const fmtVal = (v: unknown): string => {
  if (v === undefined) return "undefined";
  if (typeof v === "number" && !Number.isFinite(v)) return String(v);
  try {
    const s = JSON.stringify(v, (_k, val: unknown) => (typeof val === "number" && !Number.isFinite(val) ? String(val) : val)) ?? String(v);
    return s.length > 160 ? `${s.slice(0, 157)}...` : s;
  } catch {
    return String(v);
  }
};

/** Owning crate for a diverging field: world state, packets, or core (rng/meta/tick/schema). */
export function crateForField(field: string): string {
  const head = field.split(/[.[]/)[0] ?? "";
  if (head === "blocks" || head === "entities") return "mchyper-world";
  if (head === "packets") return "mchyper-proto";
  return "mchyper-core";
}

function resolveEps(expected: Trace, actual: Trace, opts?: DiffOptions): ResolvedEps {
  const pick = (...vals: (number | undefined)[]) => vals.find((v) => v !== undefined);
  const posEps = pick(opts?.posEps, opts?.eps, opts?.tolerance?.posEps, expected.tolerance?.posEps, actual.tolerance?.posEps, DEFAULT_EPS)!;
  const velEps = pick(opts?.velEps, opts?.eps, opts?.tolerance?.velEps, expected.tolerance?.velEps, actual.tolerance?.velEps, DEFAULT_EPS)!;
  for (const [name, v] of [["posEps", posEps], ["velEps", velEps]] as const) {
    if (typeof v !== "number" || !Number.isFinite(v) || v < 0) throw new RangeError(`${name} must be a finite number >= 0, got ${String(v)}`);
  }
  return { posEps, velEps };
}

const epsFor = (kind: EpsKind, eps: ResolvedEps) => (kind === "pos" ? eps.posEps : kind === "vel" ? eps.velEps : 0);
const kindForKey = (key: string): EpsKind => (/^(pos|position)$/i.test(key) ? "pos" : /^(vel|velocity|motion)$/i.test(key) ? "vel" : "exact");

function deepCompare(expected: unknown, actual: unknown, path: string, kind: EpsKind, eps: ResolvedEps): Divergence | null {
  if (typeof expected === "number" || typeof actual === "number") {
    if (typeof expected !== "number" || typeof actual !== "number") return { field: path, expected, actual };
    if (Number.isNaN(expected) || Number.isNaN(actual)) return { field: path, expected, actual, delta: NaN };
    if (expected === actual) return null;
    const delta = Math.abs(expected - actual);
    return delta <= epsFor(kind, eps) ? null : { field: path, expected, actual, delta };
  }
  if (Array.isArray(expected) || Array.isArray(actual)) {
    if (!Array.isArray(expected) || !Array.isArray(actual)) return { field: path, expected, actual };
    if (expected.length !== actual.length) return { field: `${path}.length`, expected: expected.length, actual: actual.length, delta: Math.abs(expected.length - actual.length) };
    for (let i = 0; i < expected.length; i++) {
      const d = deepCompare(expected[i], actual[i], `${path}[${i}]`, kind, eps);
      if (d) return d;
    }
    return null;
  }
  if (isRecord(expected) || isRecord(actual)) {
    if (!isRecord(expected) || !isRecord(actual)) return { field: path, expected, actual };
    for (const key of [...new Set([...sortedKeys(expected), ...sortedKeys(actual)])].sort(cmpStr)) {
      const child = path ? `${path}.${key}` : key;
      if (!(key in expected)) return { field: child, expected: undefined, actual: actual[key] };
      if (!(key in actual)) return { field: child, expected: expected[key], actual: undefined };
      const childKind = kindForKey(key);
      const d = deepCompare(expected[key], actual[key], child, childKind === "exact" ? kind : childKind, eps);
      if (d) return d;
    }
    return null;
  }
  return expected === actual ? null : { field: path, expected, actual };
}

function normalizeBlocks(input: unknown): Map<string, unknown> {
  const out = new Map<string, unknown>();
  if (Array.isArray(input)) {
    input.forEach((entry, i) => {
      if (!isRecord(entry)) return out.set(String(i), entry);
      const posKey = Array.isArray(entry.pos) ? (entry.pos as unknown[]).join(",")
        : typeof entry.x === "number" && typeof entry.z === "number" ? `${entry.x},${entry.y ?? 0},${entry.z}`
        : typeof entry.key === "string" ? entry.key
        : typeof entry.id === "string" ? entry.id
        : typeof entry.pos === "string" ? entry.pos
        : String(i);
      const rest: Record<string, unknown> = {};
      for (const k of sortedKeys(entry)) if (!["pos", "x", "y", "z", "key", "id"].includes(k)) rest[k] = entry[k];
      const value = "state" in entry ? entry.state : !("block" in entry) && Object.keys(rest).length <= 1 && "type" in rest ? rest.type : Object.keys(rest).length === 1 && "block" in rest ? rest.block : rest;
      out.set(posKey, value);
    });
  } else if (isRecord(input)) {
    for (const k of sortedKeys(input)) out.set(k, input[k]);
  }
  return out;
}

function normalizeEntities(input: unknown): Map<string, unknown> {
  const out = new Map<string, unknown>();
  if (Array.isArray(input)) {
    input.forEach((entry, i) => {
      const id = isRecord(entry) && (typeof entry.id === "string" || typeof entry.id === "number") ? String(entry.id)
        : isRecord(entry) && (typeof entry.entityId === "string" || typeof entry.entityId === "number") ? String(entry.entityId)
        : isRecord(entry) && typeof entry.uuid === "string" ? entry.uuid
        : String(i);
      out.set(id, entry);
    });
  } else if (isRecord(input)) {
    for (const k of sortedKeys(input)) out.set(k, input[k]);
  }
  return out;
}

function compareTick(expected: TraceTick, actual: TraceTick, eps: ResolvedEps): Divergence | null {
  const eb = normalizeBlocks(expected.blocks);
  const ab = normalizeBlocks(actual.blocks);
  for (const key of [...new Set([...eb.keys(), ...ab.keys()])].sort(cmpStr)) {
    if (!ab.has(key)) return { field: `blocks.${key}`, expected: eb.get(key), actual: undefined };
    if (!eb.has(key)) return { field: `blocks.${key}`, expected: undefined, actual: ab.get(key) };
    const d = deepCompare(eb.get(key), ab.get(key), `blocks.${key}`, "exact", eps);
    if (d) return d;
  }
  const ee = normalizeEntities(expected.entities);
  const ae = normalizeEntities(actual.entities);
  for (const id of [...new Set([...ee.keys(), ...ae.keys()])].sort(cmpStr)) {
    if (!ae.has(id)) return { field: `entities.${id}`, expected: ee.get(id), actual: undefined };
    if (!ee.has(id)) return { field: `entities.${id}`, expected: undefined, actual: ae.get(id) };
    const d = deepCompare(ee.get(id), ae.get(id), `entities.${id}`, "exact", eps);
    if (d) return d;
  }
  const pkt = deepCompare(expected.packets ?? [], actual.packets ?? [], "packets", "exact", eps);
  if (pkt) return pkt;
  const rng = deepCompare(expected.rngDraws ?? [], actual.rngDraws ?? [], "rngDraws", "exact", eps);
  if (rng) return rng;
  const handled = new Set(["tick", "blocks", "entities", "packets", "rngDraws"]);
  for (const key of [...new Set([...sortedKeys(expected), ...sortedKeys(actual)])].sort(cmpStr)) {
    if (handled.has(key)) continue;
    if (!(key in expected)) return { field: key, expected: undefined, actual: actual[key] };
    if (!(key in actual)) return { field: key, expected: expected[key], actual: undefined };
    const d = deepCompare(expected[key], actual[key], key, kindForKey(key), eps);
    if (d) return d;
  }
  return null;
}

function sameResult(ticksCompared: number): DiffResult {
  return {
    same: true, status: "SAME", tick: null, divergingTick: null, field: null, path: null,
    expected: undefined, actual: undefined, crate: null, crateHint: null, hint: null,
    ticksCompared, message: `SAME (${ticksCompared} tick${ticksCompared === 1 ? "" : "s"} compared)`,
  };
}

function divergedResult(tick: number | null, div: Divergence, ticksCompared: number): DiffResult {
  const crate = crateForField(div.field);
  const deltaPart = div.delta !== undefined ? ` delta=${fmtVal(div.delta)}` : "";
  const tickPart = tick !== null ? ` tick=${tick}` : "";
  return {
    same: false, status: "DIVERGED", tick, divergingTick: tick, field: div.field, path: div.field,
    expected: div.expected, actual: div.actual, delta: div.delta, crate, crateHint: crate, hint: crate,
    ticksCompared,
    message: `DIVERGED${tickPart} field=${div.field} expected=${fmtVal(div.expected)} actual=${fmtVal(div.actual)}${deltaPart} crate=${crate}`,
  };
}

/**
 * Compares two mchyper-trace-v1 traces tick by tick (ascending tick order, deterministic field order) and reports
 * only the first diverging tick and field. Floating point uses posEps/velEps; NaN diverges against everything,
 * including NaN; packet order matters; missing or extra blocks/entities diverge.
 */
export function diffTraces(expected: Trace, actual: Trace, opts?: DiffOptions): DiffResult {
  if (!isRecord(expected) || !isRecord(actual)) throw new TypeError("diffTraces expects two trace objects");
  const eps = resolveEps(expected, actual, opts);
  const schemaBad = (expected.schema !== undefined && expected.schema !== TRACE_SCHEMA) || (actual.schema !== undefined && actual.schema !== TRACE_SCHEMA) || (expected.schema !== undefined && actual.schema !== undefined && expected.schema !== actual.schema);
  if (schemaBad) {
    return divergedResult(null, { field: "schema", expected: expected.schema, actual: actual.schema }, 0);
  }
  const keyOf = (t: TraceTick, i: number) => (typeof t?.tick === "number" && Number.isFinite(t.tick) ? `n:${t.tick}` : `i:${i}`);
  const byTick = (ticks: TraceTick[] | undefined) => {
    const m = new Map<string, { tick: TraceTick; num: number | null; ord: number }>();
    (ticks ?? []).forEach((t, i) => {
      if (!isRecord(t)) return;
      const k = keyOf(t, i);
      if (!m.has(k)) m.set(k, { tick: t, num: typeof t.tick === "number" && Number.isFinite(t.tick) ? t.tick : null, ord: i });
    });
    return m;
  };
  const em = byTick(expected.ticks);
  const am = byTick(actual.ticks);
  const keys = [...new Set([...em.keys(), ...am.keys()])].sort((a, b) => {
    const ea = em.get(a) ?? am.get(a)!;
    const eb = em.get(b) ?? am.get(b)!;
    const na = ea.num ?? Number.MAX_SAFE_INTEGER + ea.ord;
    const nb = eb.num ?? Number.MAX_SAFE_INTEGER + eb.ord;
    return na !== nb ? na - nb : cmpStr(a, b);
  });
  for (let idx = 0; idx < keys.length; idx++) {
    const key = keys[idx]!;
    const e = em.get(key);
    const a = am.get(key);
    const tickNum = (e ?? a)!.num;
    if (!e || !a) {
      const div: Divergence = { field: "tick", expected: e?.tick.tick, actual: a?.tick.tick };
      return divergedResult(tickNum, div, idx + 1);
    }
    const tickValue = typeof e.tick.tick === "number" ? e.tick.tick : tickNum;
    const d = compareTick(e.tick, a.tick, eps);
    if (d) return divergedResult(tickValue, d, idx + 1);
  }
  return sameResult(keys.length);
}

/** What decides whether a change is right: the truth packs, the recordings and their replay drivers, the workflows that run them. */
const isScorer = (f: string) => /^(truth-pack|fixtures\/golden|tools\/playable|agent\/session|\.github)\//.test(f) || ["agent/session.ts", "blood-server/mc-proto/replay.blood", "tools/parity-diff.ts"].includes(f);
/** What is judged by it: the game's own code, whichever package it is in. */
const isProduct = (f: string) => /^(blood-[^/]+|agent|door-two)\//.test(f) && !isScorer(f);

/** Anti-Goodharting guard: one change set must not touch both what judges and what is judged. Words alone (.md) are neither. */
export function checkGoldenGuard(changedFiles: string[]): GoldenGuardResult {
  const norm = [...new Set(changedFiles.map((f) => f.replaceAll("\\", "/").replace(/^(\.\/)+/, "")).filter(Boolean))];
  const goldenFiles = norm.filter((f) => isScorer(f) && !f.endsWith(".md"));
  const implementationFiles = norm.filter((f) => isProduct(f) && !f.endsWith(".md"));
  const violated = goldenFiles.length > 0 && implementationFiles.length > 0;
  const some = (files: string[]) => files.slice(0, 5).join(", ") + (files.length > 5 ? ` and ${files.length - 5} more` : "");
  const message = violated
    ? `guard violated: recordings, scorers and workflows change on their own. Move them or the game's code to another pull request: ${some(goldenFiles)} changed with ${some(implementationFiles)}`
    : "guard ok: what judges and what is judged are not changed together";
  return { ok: !violated, violated, goldenFiles, golden: goldenFiles, implementationFiles, implementation: implementationFiles, message };
}

/** Planted-bug check: true only when the broken trace really does diverge from the expected trace. */
export function negativeControl(expected: Trace, broken: Trace, opts?: DiffOptions): DiffResult {
  return diffTraces(expected, broken, opts);
}

// ---------------- CLI ----------------

const USAGE = [
  "usage:",
  "  bun tools/parity-diff.ts <expected.json> <actual.json> [--eps <num>] [--json]",
  "  bun tools/parity-diff.ts --golden <expected.json> <actual.json> [--eps <num>] [--json]",
  "  bun tools/parity-diff.ts --check-guard [git-ref-range|--staged]",
  "  bun tools/parity-diff.ts --negative-control <expected.json> <broken.json>",
].join("\n");

function truncValue(v: unknown): unknown {
  if (v === undefined) return undefined;
  const s = fmtVal(v);
  return s.length <= 160 ? v : s;
}

function printDiff(result: DiffResult, json: boolean): void {
  if (json) {
    const out = {
      same: result.same, status: result.status, tick: result.tick, divergingTick: result.divergingTick,
      field: result.field, path: result.path, expected: truncValue(result.expected), actual: truncValue(result.actual),
      delta: result.delta, crate: result.crate, crateHint: result.crateHint, ticksCompared: result.ticksCompared,
      message: result.message.slice(0, 400),
    };
    const line = JSON.stringify(out);
    console.log(line.length <= 1024 ? line : line.slice(0, 1021) + "...");
    return;
  }
  console.log(result.message.slice(0, 1000));
}

function loadTrace(path: string): Trace {
  let text: string;
  try {
    text = readFileSync(path, "utf8");
  } catch (e) {
    throw new Error(`cannot read trace ${path}: ${(e as Error).message}`);
  }
  try {
    return JSON.parse(text) as Trace;
  } catch (e) {
    throw new Error(`cannot parse trace ${path}: ${(e as Error).message}`);
  }
}

function gitChangedFiles(range: string | undefined): string[] {
  const git = which("git");
  if (!git) throw new Error("git is not on PATH (needed for --check-guard)");
  const run = (args: string[]) => Bun.spawnSync([git, ...args], { stdout: "pipe", stderr: "pipe" });
  const toFiles = (r: ReturnType<typeof run>) => new TextDecoder().decode(r.stdout).split("\n").map((s) => s.trim()).filter(Boolean);
  let files: string[] = [];
  if (range === "--staged" || range === "--cached") {
    const r = run(["diff", "--cached", "--name-only"]);
    if (r.exitCode !== 0) throw new Error(`git diff --cached failed: ${new TextDecoder().decode(r.stderr).trim()}`);
    files = toFiles(r);
  } else if (range) {
    const r = run(["diff", "--name-only", range]);
    if (r.exitCode !== 0) throw new Error(`git diff --name-only ${range} failed: ${new TextDecoder().decode(r.stderr).trim()}`);
    files = toFiles(r);
  } else {
    const r = run(["diff", "--name-only", "HEAD~1..HEAD"]);
    if (r.exitCode === 0) {
      files = toFiles(r);
    } else {
      const staged = run(["diff", "--cached", "--name-only"]);
      files = staged.exitCode === 0 ? toFiles(staged) : [];
    }
  }
  return files;
}

export function cli(argv: string[]): number {
  const json = argv.includes("--json");
  try {
    if (argv.length === 0 || argv.includes("--help") || argv.includes("-h")) {
      console.log(USAGE);
      return argv.length === 0 ? 2 : 0;
    }
    const guardIdx = argv.findIndex((a) => a === "--check-guard" || a.startsWith("--check-guard="));
    if (guardIdx >= 0) {
      let range: string | undefined;
      const inline = argv[guardIdx]!.split("=", 2)[1];
      if (inline) range = inline;
      else {
        const next = argv[guardIdx + 1];
        if (next && !next.startsWith("--")) range = next;
        else if (next === "--staged" || next === "--cached") range = next;
      }
      const result = checkGoldenGuard(gitChangedFiles(range));
      console.log(json ? JSON.stringify({ ok: result.ok, violated: result.violated, goldenFiles: result.goldenFiles, implementationFiles: result.implementationFiles, message: result.message.slice(0, 400) }) : `${result.violated ? "DIVERGED" : "SAME"} ${result.message}`.slice(0, 1000));
      return result.violated ? 1 : 0;
    }
    const ncIdx = argv.findIndex((a) => a === "--negative-control");
    let eps: number | undefined;
    let goldenPath: string | undefined;
    const positionals: string[] = [];
    for (let i = 0; i < argv.length; i++) {
      const a = argv[i]!;
      if (a === "--negative-control") continue;
      if (a === "--json") continue;
      if (a === "--eps") {
        const v = argv[++i];
        if (v === undefined) throw new Error("--eps needs a number");
        eps = Number(v);
      } else if (a.startsWith("--eps=")) {
        eps = Number(a.slice("--eps=".length));
      } else if (a === "--golden") {
        const v = argv[++i];
        if (v === undefined || v.startsWith("--")) throw new Error("--golden needs a file path");
        goldenPath = v;
      } else if (a.startsWith("--golden=")) {
        const v = a.slice("--golden=".length);
        if (!v) throw new Error("--golden needs a file path");
        goldenPath = v;
      } else if (a.startsWith("--")) {
        throw new Error(`unknown flag ${a}`);
      } else {
        positionals.push(a);
      }
    }
    if (eps !== undefined && (!Number.isFinite(eps) || eps < 0)) throw new Error("--eps must be a finite number >= 0");
    let expectedPath: string;
    let actualPath: string;
    if (goldenPath !== undefined) {
      if (positionals.length !== 1) {
        console.error(USAGE);
        return 2;
      }
      expectedPath = goldenPath;
      actualPath = positionals[0]!;
    } else {
      if (positionals.length !== 2) {
        console.error(USAGE);
        return 2;
      }
      [expectedPath, actualPath] = positionals as [string, string];
    }
    const expected = loadTrace(expectedPath);
    const actual = loadTrace(actualPath);
    const result = diffTraces(expected, actual, eps !== undefined ? { eps } : undefined);
    if (ncIdx >= 0) {
      if (result.same) {
        console.log(json ? JSON.stringify({ ok: false, same: true, status: "SAME", message: "negative-control FAILED: broken trace falsely passed parity" }) : "DIVERGED negative-control FAILED: broken trace falsely passed parity (SAME)");
        return 1;
      }
      console.log(json ? JSON.stringify({ ok: true, same: false, status: result.status, tick: result.tick, field: result.field, crate: result.crate, message: `negative-control OK: divergence detected (${result.message})`.slice(0, 400) }) : `SAME negative-control OK: divergence detected (${result.message})`.slice(0, 1000));
      return 0;
    }
    printDiff(result, json);
    return result.same ? 0 : 1;
  } catch (e) {
    console.error(e instanceof Error ? e.message : String(e));
    return 2;
  }
}

if (import.meta.main) {
  process.exitCode = cli(process.argv.slice(2));
}
