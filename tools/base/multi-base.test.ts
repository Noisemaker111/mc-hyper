// Multi-base planner: N tiled planBase builds, disjoint chunk islands, exact totals, closed CLI.
import { expect, test } from "bun:test";
import {
  assertDisjointBases,
  formatMultiBaseSummary,
  parseMultiBaseArgs,
  planMultiBase,
} from "./multi-base.ts";

test("4 bases at stride 256: origins tile 2x2 and totals are 800 pipes / 256 drawers / 160 mobs / 400 items", () => {
  const plan = planMultiBase({ bases: 4, stride: 256 });
  expect(plan.entries.map((e) => [e.origin.x, e.origin.z])).toEqual([[0, 0], [256, 0], [0, 256], [256, 256]]);
  expect(plan.totals).toMatchObject({
    bases: 4, pipes: 800, drawers: 256, ae2Networks: 4, mobs: 160, items: 400, entities: 560,
  });
  expect(plan.totalPipes).toBe(800);
  expect(plan.totalDrawers).toBe(256);
  expect(plan.totalAe2Networks).toBe(4);
  expect(plan.totalMobs).toBe(160);
  expect(plan.totalItems).toBe(400);
  expect(plan.totals.forceloadedChunks).toBeGreaterThan(0);
  expect(plan.totals.commands).toBe(plan.entries.reduce((s, e) => s + e.commandCount, 0));
  expect(plan.totals.commands).toBeGreaterThan(0);
});

test("each entry carries shifted command batches from planBase with no coordinate collisions", () => {
  const plan = planMultiBase({ bases: 4 });
  for (const e of plan.entries) {
    expect(e.commands.length).toBe(e.commandCount);
    expect(e.commands).toEqual(e.plan.steps.flatMap((s) => s.lines));
    expect(e.pipes).toBe(e.plan.geo.pipes.length);
    expect(e.drawers).toBe(64);
    // every pipe of this base sits inside its own chunk box
    for (const p of e.plan.geo.pipes) {
      expect(p.pos.x >> 4).toBeGreaterThanOrEqual(e.chunks.x0);
      expect(p.pos.x >> 4).toBeLessThanOrEqual(e.chunks.x1);
      expect(p.pos.z >> 4).toBeGreaterThanOrEqual(e.chunks.z0);
      expect(p.pos.z >> 4).toBeLessThanOrEqual(e.chunks.z1);
    }
  }
  // command sets are disjoint across bases (shifted coordinates never collide)
  const seen = new Set<string>();
  for (const e of plan.entries) for (const c of e.commands) { expect(seen.has(c)).toBe(false); seen.add(c); }
  expect(() => assertDisjointBases(plan)).not.toThrow();
  expect(() => assertDisjointBases(plan.entries)).not.toThrow();
});

test("assertDisjointBases throws on overlapping islands and small strides are rejected", () => {
  expect(() => planMultiBase({ bases: 4, stride: 16 })).toThrow(/overlap|disjoint/);
  const plan = planMultiBase({ bases: 2 });
  const tampered = { ...plan, entries: plan.entries.map((e, i) => (i === 1 ? { ...e, chunks: { ...plan.entries[0].chunks }, bounds: { ...plan.entries[0].bounds } } : e)) };
  expect(() => assertDisjointBases(tampered)).toThrow(/overlap|disjoint/);
});

test("bases bounds and origin/baseY shifting are honoured", () => {
  expect(() => planMultiBase({ bases: 0 })).toThrow(/1\.\.16/);
  expect(() => planMultiBase({ bases: 17 })).toThrow(/1\.\.16/);
  expect(() => planMultiBase({ bases: 1.5 })).toThrow(/1\.\.16/);
  const one = planMultiBase({ bases: 1, originX: 1000, originZ: -512, baseY: 180 });
  expect(one.entries[0].origin).toEqual({ x: 1000, z: -512 });
  expect(one.entries[0].chunkOrigin).toEqual({ x: 62, z: -32 });
  expect(one.spec.y).toBe(180);
  expect(one.entries[0].plan.geo.controller.y).toBe(190);
  const sixteen = planMultiBase({ bases: 16 });
  expect(sixteen.entries).toHaveLength(16);
  expect(sixteen.totals.pipes).toBe(3200);
  expect(() => assertDisjointBases(sixteen)).not.toThrow();
});

test("formatMultiBaseSummary stays <=1.5KB and names every aggregate", () => {
  const s = formatMultiBaseSummary(planMultiBase({ bases: 4 }));
  expect(s.length).toBeLessThanOrEqual(1536);
  for (const frag of ["pipes=800", "drawers=256", "ae2_networks=4", "mobs=160", "items=400", "forceloaded_chunks=", "commands="]) {
    expect(s).toContain(frag);
  }
  const big = formatMultiBaseSummary(planMultiBase({ bases: 16 }));
  expect(big.length).toBeLessThanOrEqual(1536);
});

test("parseMultiBaseArgs defaults, accepts flags, and rejects unknown/missing/invalid closed-flag style", () => {
  expect(parseMultiBaseArgs([])).toEqual({ bases: 4, stride: 256, originX: 0, originZ: 0, baseY: 200, json: false });
  expect(parseMultiBaseArgs(["--bases", "2", "--stride", "512", "--json"])).toEqual({ bases: 2, stride: 512, originX: 0, originZ: 0, baseY: 200, json: true });
  expect(() => parseMultiBaseArgs(["--bogus"])).toThrow("Unknown flag: --bogus");
  expect(() => parseMultiBaseArgs(["--bases"])).toThrow("Missing value for --bases");
  expect(() => parseMultiBaseArgs(["--bases", "x"])).toThrow("Invalid --bases x");
});
