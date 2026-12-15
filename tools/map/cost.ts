// Maps async-profiler collapsed stacks (`--sig` raw or deobfuscated) onto Server Map rows (M2: exercise).
// Pure functions: no server, no hardcoded mod or game names. Computes inclusive and self main-thread ms/tick
// per matched row, identifies the hottest direct callee inside each row, and surfaces unmapped hot methods.
import type { Row, RowCost } from "./corpus.ts";

export interface ParsedFrame {
  cls: string; // JVM internal name with '/', e.g. a/b/Foo
  method: string;
  desc?: string; // JVM descriptor if present (--sig), e.g. (IIZ)Ljava/lang/Object;
  raw: string;
}

export interface MethodSamples {
  cls: string;
  method: string;
  desc?: string;
  inclusive: number;
  self: number;
  callees: Map<string, number>;
}

export interface ProfileAttribution {
  totalSamples: number;
  matchedThread: string;
  byExact: Map<string, MethodSamples>; // cls + "." + method + desc (when --sig present)
  byMethod: Map<string, MethodSamples>; // cls + "." + method (always populated)
}

export interface ExerciseMeta {
  scenario: string;
  target: string;
  profile: string;
  ticks: number;
  intervalMs: number;
  measuredAt?: string;
  thread?: string; // default "[Server thread]"; pass "*" for all threads
}

export interface UnmappedHotspot {
  cls: string;
  method: string;
  desc?: string;
  samples: number;
  selfSamples: number;
  msPerTick: number;
  selfMsPerTick: number;
  pctMain: number;
  hotCallee?: string;
}

export interface ExerciseReport {
  rows: Row[];
  measuredCount: number;
  newlyMeasured: number;
  totalMainSamples: number;
  mainCpuMsPerTick: number;
  ranked: Row[]; // rows with measured cost > 0, sorted by msPerTick desc
  unmapped: UnmappedHotspot[]; // top non-JDK methods not matched to any row
}

const JDK_OR_VM = /^(?:java\/|javax\/|jdk\/|sun\/|com\/sun\/|\[)/;

/** Parses one async-profiler collapsed frame (with or without `--sig`, slash or dot class path). */
export function parseCollapsedFrame(frame: string): ParsedFrame | null {
  const s = frame.trim();
  if (!s || s.startsWith("[")) return null;
  // Strip async-profiler frame type suffix (_[j], _[i], _[k], _[0], etc.)
  const core = s.replace(/_\[[a-z0-9]\]$/, "");
  const paren = core.indexOf("(");
  const headRaw = paren >= 0 ? core.slice(0, paren) : core;
  // Strip hidden-class address suffixes (.0x1234abcd or /0x1234abcd)
  const head = headRaw.replace(/[./]0x[0-9a-f]+(?=[./]|$)/g, "");
  const dot = head.lastIndexOf(".");
  if (dot <= 0 || dot === head.length - 1) return null;
  const cls = head.slice(0, dot).replace(/\./g, "/");
  const method = head.slice(dot + 1);
  let desc: string | undefined;
  if (paren >= 0) {
    // async-profiler uses '|' or ';' inside descriptors depending on version, and '.' or '/' for class names
    desc = core.slice(paren).replace(/\|/g, ";").replace(/\./g, "/");
  }
  return { cls, method, desc, raw: core };
}

function addSamples(
  map: Map<string, MethodSamples>,
  key: string,
  f: ParsedFrame,
  inc: number,
  self: number,
  calleeKey?: string,
) {
  let rec = map.get(key);
  if (!rec) {
    rec = { cls: f.cls, method: f.method, desc: f.desc, inclusive: 0, self: 0, callees: new Map() };
    map.set(key, rec);
  }
  rec.inclusive += inc;
  rec.self += self;
  if (calleeKey) rec.callees.set(calleeKey, (rec.callees.get(calleeKey) ?? 0) + inc);
}

/** Aggregates inclusive and self sample counts from collapsed stack text. */
export function parseCollapsedProfile(text: string, threadFilter = "[Server thread]"): ProfileAttribution {
  const byExact = new Map<string, MethodSamples>();
  const byMethod = new Map<string, MethodSamples>();
  let totalSamples = 0;

  for (const rawLine of text.split("\n")) {
    const line = rawLine.trim();
    if (!line) continue;
    const sp = line.lastIndexOf(" ");
    if (sp <= 0) continue;
    const count = Number(line.slice(sp + 1));
    if (!Number.isFinite(count) || count <= 0) continue;

    const parts = line.slice(0, sp).split(";");
    const hasThread = parts[0].startsWith("[");
    const thread = hasThread ? parts[0].replace(/ tid=\d+\]$/, "]").replace(/\d+/g, "#") : "[?]";
    if (threadFilter !== "*" && thread !== threadFilter) continue;

    totalSamples += count;
    const frames = parts.slice(hasThread ? 1 : 0).map(parseCollapsedFrame);
    const seenMethod = new Set<string>();
    const seenExact = new Set<string>();

    for (let i = 0; i < frames.length; i++) {
      const f = frames[i];
      if (!f) continue;
      const isLeaf = i === frames.length - 1;
      const next = i + 1 < frames.length ? frames[i + 1] : null;
      const calleeKey = next ? `${next.cls}.${next.method}` : undefined;

      const mk = `${f.cls}.${f.method}`;
      const addIncM = seenMethod.has(mk) ? 0 : count;
      seenMethod.add(mk);
      addSamples(byMethod, mk, f, addIncM, isLeaf ? count : 0, addIncM > 0 ? calleeKey : undefined);

      if (f.desc) {
        const ek = `${mk}${f.desc}`;
        const addIncE = seenExact.has(ek) ? 0 : count;
        seenExact.add(ek);
        addSamples(byExact, ek, f, addIncE, isLeaf ? count : 0, addIncE > 0 ? calleeKey : undefined);
      }
    }
  }

  return { totalSamples, matchedThread: threadFilter, byExact, byMethod };
}

function topCallee(m: MethodSamples): string | undefined {
  let best: string | undefined;
  let bestN = 0;
  for (const [k, v] of m.callees) {
    if (v > bestN) { bestN = v; best = k; }
  }
  return best;
}

const msOf = (samples: number, intervalMs: number, ticks: number) =>
  +((samples * intervalMs) / Math.max(1, ticks)).toFixed(3);

const pctOf = (samples: number, total: number) =>
  total > 0 ? +((100 * samples) / total).toFixed(2) : 0;

/** Attaches measured profile cost to matching Server Map rows and ranks both matched rows and unmapped hotspots. */
export function attachProfileCost(
  rows: Row[],
  profileText: string,
  meta: ExerciseMeta,
  unmappedLimit = 20,
): ExerciseReport {
  const attr = parseCollapsedProfile(profileText, meta.thread ?? "[Server thread]");
  const measuredAt = meta.measuredAt ?? new Date().toISOString();
  const matchedMethodKeys = new Set<string>();
  const outRows: Row[] = [];
  let measuredCount = 0;
  let newlyMeasured = 0;

  for (const row of rows) {
    const mk = `${row.where.class}.${row.where.method}`;
    const ek = `${mk}${row.where.desc}`;
    const hit = attr.byExact.get(ek) ?? attr.byMethod.get(mk);
    if (hit && hit.inclusive > 0) {
      matchedMethodKeys.add(mk);
      measuredCount++;
      const nextStatus = row.status === "found" ? "measured" : row.status;
      if (row.status === "found") newlyMeasured++;
      const cost: RowCost = {
        scenario: meta.scenario,
        target: meta.target,
        profile: meta.profile,
        ticks: meta.ticks,
        intervalMs: meta.intervalMs,
        samples: hit.inclusive,
        selfSamples: hit.self,
        msPerTick: msOf(hit.inclusive, meta.intervalMs, meta.ticks),
        selfMsPerTick: msOf(hit.self, meta.intervalMs, meta.ticks),
        pctMain: pctOf(hit.inclusive, attr.totalSamples),
        ...(topCallee(hit) ? { hotCallee: topCallee(hit) } : {}),
        measuredAt,
      };
      outRows.push({ ...row, status: nextStatus, cost });
    } else {
      outRows.push(row);
    }
  }

  const ranked = outRows
    .filter((r) => r.cost && r.cost.samples > 0)
    .sort((a, b) => (b.cost!.msPerTick - a.cost!.msPerTick) || (b.score - a.score) || a.where.class.localeCompare(b.where.class));

  // Unmapped hot methods (non-JDK, non-VM, with package path so they look like real bytecode methods)
  const unmapped: UnmappedHotspot[] = [];
  for (const [mk, rec] of attr.byMethod) {
    if (matchedMethodKeys.has(mk)) continue;
    if (JDK_OR_VM.test(rec.cls) || !rec.cls.includes("/")) continue;
    if (rec.cls.includes("$Lambda")) continue;
    unmapped.push({
      cls: rec.cls,
      method: rec.method,
      ...(rec.desc ? { desc: rec.desc } : {}),
      samples: rec.inclusive,
      selfSamples: rec.self,
      msPerTick: msOf(rec.inclusive, meta.intervalMs, meta.ticks),
      selfMsPerTick: msOf(rec.self, meta.intervalMs, meta.ticks),
      pctMain: pctOf(rec.inclusive, attr.totalSamples),
      ...(topCallee(rec) ? { hotCallee: topCallee(rec) } : {}),
    });
  }
  unmapped.sort((a, b) => (b.selfMsPerTick - a.selfMsPerTick) || (b.msPerTick - a.msPerTick));

  return {
    rows: outRows,
    measuredCount,
    newlyMeasured,
    totalMainSamples: attr.totalSamples,
    mainCpuMsPerTick: msOf(attr.totalSamples, meta.intervalMs, meta.ticks),
    ranked,
    unmapped: unmapped.slice(0, unmappedLimit),
  };
}
