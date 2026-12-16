#!/usr/bin/env bun
// N simultaneous lived-in bases tiled from planBase: independent chunk islands
// spaced `stride` blocks apart so bases never share a force-loaded chunk box.
// CLI: bun tools/base/multi-base.ts [--bases 4] [--stride 256] [--json]
// Pure planner (no server); unknown flags exit 2.
import { planBase, type BasePlan, type BaseSpec } from "./plan.ts";

export const USAGE =
  "Usage: bun tools/base/multi-base.ts [--bases <1..16>] [--stride <blocks>] [--origin-x <n>] [--origin-z <n>] [--base-y <n>] [--json]";

/** Per-base spec sized so 4 bases total 800 pipes, 256 drawers, 160 mobs, 400 items. */
export const MULTI_BASE_SPEC: BaseSpec = {
  y: 200,
  pipes: 200,
  extractors: 20,
  destinations: 40,
  drawers: 64,
  mobs: 40,
  items: 100,
  actions: { everyS: 4, windowS: 3 },
};

export interface MultiBaseOpts {
  bases: number;
  stride?: number;
  originX?: number;
  originZ?: number;
  baseY?: number;
  spec?: BaseSpec;
}

export interface ChunkBox { x0: number; z0: number; x1: number; z1: number }
export interface BlockBox { x0: number; z0: number; x1: number; z1: number }

export interface MultiBaseEntry {
  index: number;
  origin: { x: number; z: number };
  chunkOrigin: { x: number; z: number };
  chunks: ChunkBox;
  bounds: BlockBox;
  plan: BasePlan;
  commands: string[];
  commandCount: number;
  pipes: number;
  drawers: number;
  ae2Networks: number;
  mobs: number;
  items: number;
  forceloadedChunks: number;
}

export interface MultiBaseTotals {
  bases: number;
  pipes: number;
  extractors: number;
  destinations: number;
  drawers: number;
  ae2Networks: number;
  mobs: number;
  items: number;
  entities: number;
  forceloadedChunks: number;
  commands: number;
}

export interface MultiBasePlan {
  bases: number;
  stride: number;
  originX: number;
  originZ: number;
  baseY: number;
  spec: BaseSpec;
  entries: MultiBaseEntry[];
  totals: MultiBaseTotals;
  // flat aliases for callers that read totals off the plan directly
  totalPipes: number;
  totalDrawers: number;
  totalAe2Networks: number;
  totalMobs: number;
  totalItems: number;
  totalEntities: number;
  totalForceloadedChunks: number;
  totalCommands: number;
}

const chunkCount = (c: ChunkBox): number => (c.x1 - c.x0 + 1) * (c.z1 - c.z0 + 1);

function boundsOf(chunks: ChunkBox): BlockBox {
  return { x0: chunks.x0 << 4, z0: chunks.z0 << 4, x1: (chunks.x1 << 4) + 15, z1: (chunks.z1 << 4) + 15 };
}

/** Throws if any two entries' chunk boxes (or block bounds) overlap. Accepts a plan or entries. */
export function assertDisjointBases(input: MultiBasePlan | MultiBaseEntry[]): void {
  const entries = Array.isArray(input) ? input : input.entries;
  for (let i = 0; i < entries.length; i++) {
    for (let j = i + 1; j < entries.length; j++) {
      const a = entries[i].bounds ?? boundsOf(entries[i].chunks);
      const b = entries[j].bounds ?? boundsOf(entries[j].chunks);
      const overlap = a.x0 <= b.x1 && b.x0 <= a.x1 && a.z0 <= b.z1 && b.z0 <= a.z1;
      if (overlap) throw new Error(`bases ${i} and ${j} overlap: chunk boxes are not disjoint`);
    }
  }
}

export function planMultiBase(opts: MultiBaseOpts): MultiBasePlan {
  const bases = opts.bases;
  if (!Number.isInteger(bases) || bases < 1 || bases > 16) throw new Error(`--bases ${bases}: want an integer in 1..16`);
  const stride = opts.stride ?? 256;
  if (!Number.isInteger(stride) || stride <= 0) throw new Error(`--stride ${stride}: want a positive integer`);
  const originX = opts.originX ?? 0;
  const originZ = opts.originZ ?? 0;
  if (!Number.isInteger(originX) || !Number.isInteger(originZ)) throw new Error("--origin-x/--origin-z: want integers");
  const spec: BaseSpec = { ...(opts.spec ?? MULTI_BASE_SPEC), actions: { ...(opts.spec ?? MULTI_BASE_SPEC).actions } };
  if (opts.baseY !== undefined) {
    if (!Number.isInteger(opts.baseY)) throw new Error(`--base-y ${opts.baseY}: want an integer`);
    spec.y = opts.baseY;
  }
  const entries: MultiBaseEntry[] = [];
  for (let i = 0; i < bases; i++) {
    const origin = { x: originX + (i % 2) * stride, z: originZ + Math.floor(i / 2) * stride };
    const plan = planBase(spec, origin);
    const commands = plan.steps.flatMap((s) => s.lines);
    entries.push({
      index: i,
      origin,
      chunkOrigin: { x: origin.x >> 4, z: origin.z >> 4 },
      chunks: plan.chunks,
      bounds: boundsOf(plan.chunks),
      plan,
      commands,
      commandCount: commands.length,
      pipes: plan.geo.pipes.length,
      drawers: plan.geo.drawers.length,
      ae2Networks: spec.drawers > 0 ? 1 : 0,
      mobs: spec.mobs,
      items: spec.items,
      forceloadedChunks: chunkCount(plan.chunks),
    });
  }
  assertDisjointBases(entries);
  const totals: MultiBaseTotals = {
    bases,
    pipes: entries.reduce((s, e) => s + e.pipes, 0),
    extractors: entries.reduce((s, e) => s + e.plan.geo.extractors.length, 0),
    destinations: entries.reduce((s, e) => s + e.plan.geo.destinations.length, 0),
    drawers: entries.reduce((s, e) => s + e.drawers, 0),
    ae2Networks: entries.reduce((s, e) => s + e.ae2Networks, 0),
    mobs: entries.reduce((s, e) => s + e.mobs, 0),
    items: entries.reduce((s, e) => s + e.items, 0),
    entities: 0,
    forceloadedChunks: entries.reduce((s, e) => s + e.forceloadedChunks, 0),
    commands: entries.reduce((s, e) => s + e.commandCount, 0),
  };
  totals.entities = totals.mobs + totals.items;
  return {
    bases,
    stride,
    originX,
    originZ,
    baseY: spec.y,
    spec,
    entries,
    totals,
    totalPipes: totals.pipes,
    totalDrawers: totals.drawers,
    totalAe2Networks: totals.ae2Networks,
    totalMobs: totals.mobs,
    totalItems: totals.items,
    totalEntities: totals.entities,
    totalForceloadedChunks: totals.forceloadedChunks,
    totalCommands: totals.commands,
  };
}

export function formatMultiBaseSummary(plan: MultiBasePlan): string {
  const t = plan.totals;
  const lines: string[] = [
    `multi-base bases=${t.bases} stride=${plan.stride} origin=${plan.originX},${plan.originZ} baseY=${plan.baseY}`,
    `totals pipes=${t.pipes} drawers=${t.drawers} ae2_networks=${t.ae2Networks} mobs=${t.mobs} items=${t.items} entities=${t.entities} forceloaded_chunks=${t.forceloadedChunks} commands=${t.commands}`,
  ];
  for (const e of plan.entries) {
    lines.push(`#${e.index} origin=${e.origin.x},${e.origin.z} chunk_origin=${e.chunkOrigin.x},${e.chunkOrigin.z} chunks=${e.chunks.x0},${e.chunks.z0}..${e.chunks.x1},${e.chunks.z1} pipes=${e.pipes} drawers=${e.drawers} ae2=${e.ae2Networks} mobs=${e.mobs} items=${e.items} forceloaded_chunks=${e.forceloadedChunks} commands=${e.commandCount}`);
  }
  const joined = lines.join("\n");
  return joined.length <= 1536 ? joined : joined.slice(0, 1533) + "...";
}

export interface MultiBaseCliOpts { bases: number; stride: number; originX: number; originZ: number; baseY: number; json: boolean }

export function parseMultiBaseArgs(argv: string[]): MultiBaseCliOpts {
  const opts: MultiBaseCliOpts = { bases: 4, stride: 256, originX: 0, originZ: 0, baseY: MULTI_BASE_SPEC.y, json: false };
  const needVal = (flag: string, v: string | undefined): string => {
    if (v === undefined || v.startsWith("--")) throw new Error("Missing value for " + flag);
    return v;
  };
  const intVal = (flag: string, v: string): number => {
    const n = Number(v);
    if (!Number.isInteger(n)) throw new Error(`Invalid ${flag} ${v} (expected an integer)`);
    return n;
  };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--json") opts.json = true;
    else if (a === "--bases") opts.bases = intVal(a, needVal(a, argv[++i]));
    else if (a === "--stride") opts.stride = intVal(a, needVal(a, argv[++i]));
    else if (a === "--origin-x") opts.originX = intVal(a, needVal(a, argv[++i]));
    else if (a === "--origin-z") opts.originZ = intVal(a, needVal(a, argv[++i]));
    else if (a === "--base-y") opts.baseY = intVal(a, needVal(a, argv[++i]));
    else if (a === "-h" || a === "--help") throw new Error("__HELP__");
    else throw new Error("Unknown flag: " + a);
  }
  return opts;
}

if (import.meta.main) {
  let cli: MultiBaseCliOpts;
  try {
    cli = parseMultiBaseArgs(process.argv.slice(2));
  } catch (e) {
    const msg = (e as Error).message;
    if (msg === "__HELP__") { console.log(USAGE); process.exit(0); }
    console.error(msg + "\n" + USAGE);
    process.exit(2);
  }
  let plan: MultiBasePlan;
  try {
    plan = planMultiBase({ bases: cli.bases, stride: cli.stride, originX: cli.originX, originZ: cli.originZ, baseY: cli.baseY });
  } catch (e) {
    console.error((e as Error).message + "\n" + USAGE);
    process.exit(2);
  }
  if (cli.json) {
    console.log(JSON.stringify({
      bases: plan.bases, stride: plan.stride, originX: plan.originX, originZ: plan.originZ, baseY: plan.baseY,
      totals: plan.totals,
      entries: plan.entries.map((e) => ({
        index: e.index, origin: e.origin, chunkOrigin: e.chunkOrigin, chunks: e.chunks, bounds: e.bounds,
        pipes: e.pipes, drawers: e.drawers, ae2Networks: e.ae2Networks, mobs: e.mobs, items: e.items,
        forceloadedChunks: e.forceloadedChunks, commandCount: e.commandCount,
      })),
    }));
  } else {
    console.log(formatMultiBaseSummary(plan));
  }
}
