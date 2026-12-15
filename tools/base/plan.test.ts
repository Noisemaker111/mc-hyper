// The lived-in base plan: sizes are honoured, the Pipez network is one connected path whose every link shows in both
// pipes' states, every drawer sits in the controller's linking range, and NBT longs are the signed values Minecraft holds.
import { test, expect } from "bun:test";
import { planBase, withOverrides, blockPosLong, type BaseSpec } from "./plan.ts";
import { SCENARIOS } from "../targets.ts";

const base = SCENARIOS["lived-in"].base!;

test("every size knob is honoured, up to the big end of docs/real-lag.md", () => {
  for (const o of ["", "pipes=4000,extractors=200,destinations=400,drawers=1700,mobs=1000,items=2500", "pipes=500,drawers=200,mobs=0,items=0"]) {
    const s: BaseSpec = withOverrides(base, o);
    const p = planBase(s, { x: 0, z: 0 });
    expect(p.geo.pipes.length).toBe(s.pipes);
    expect(p.geo.extractors.length).toBe(s.extractors);
    expect(p.geo.destinations.length).toBe(s.destinations);
    expect(p.geo.drawers.length).toBe(s.drawers);
    const summons = p.steps.filter((x) => x.name.startsWith("E")).flatMap((x) => x.lines);
    expect(summons.filter((l) => l.startsWith("summon minecraft:item ")).length).toBe(s.items);
    const bees = summons.reduce((n, l) => n + (l.match(/minecraft:bee"/g)?.length ?? 0), 0);
    expect(summons.filter((l) => l.startsWith("summon ") && !l.startsWith("summon minecraft:item ")).length + bees).toBe(s.mobs);
  }
});

test("the pipe network is one path: each pipe's planned state names exactly its path neighbours (plus its barrel)", () => {
  const p = planBase(withOverrides(base, "pipes=700"), { x: 100, z: -50 });
  const at = new Map(p.geo.pipes.map((q) => [`${q.pos.x},${q.pos.y},${q.pos.z}`, q]));
  const d: Record<string, [number, number, number]> = { down: [0, -1, 0], up: [0, 1, 0], north: [0, 0, -1], south: [0, 0, 1], west: [-1, 0, 0], east: [1, 0, 0] };
  const opposite: Record<string, string> = { down: "up", up: "down", north: "south", south: "north", west: "east", east: "west" };
  // walk from the first pipe over planned connections only: it reaches every pipe
  const seen = new Set<string>(), todo = [p.geo.pipes[0]];
  while (todo.length) {
    const q = todo.pop()!;
    const k = `${q.pos.x},${q.pos.y},${q.pos.z}`;
    if (seen.has(k)) continue;
    seen.add(k);
    for (const side of q.state.split(",").filter(Boolean).map((s) => s.split("=")[0])) {
      const [dx, dy, dz] = d[side];
      const n = at.get(`${q.pos.x + dx},${q.pos.y + dy},${q.pos.z + dz}`);
      if (!n) continue; // a barrel
      expect(n.state).toContain(`${opposite[side]}=true`);
      todo.push(n);
    }
  }
  expect(seen.size).toBe(700);
  expect(at.has(`${p.geo.pipeExt.x},${p.geo.pipeExt.y},${p.geo.pipeExt.z}`)).toBe(false);
  expect(Math.abs(p.geo.pipeExt.x - p.geo.pipeEnd.x) + Math.abs(p.geo.pipeExt.z - p.geo.pipeEnd.z)).toBe(1);
});

test("drawers stay in the controller's linking range (8) and the build clears every part's volume", () => {
  const p = planBase(withOverrides(base, "drawers=2312"), { x: 0, z: 0 });
  const c = p.geo.controller;
  for (const d of p.geo.drawers) expect(Math.max(Math.abs(d.x - c.x), Math.abs(d.y - c.y), Math.abs(d.z - c.z))).toBeLessThanOrEqual(8);
  expect(() => planBase(withOverrides(base, "drawers=2313"), { x: 0, z: 0 })).toThrow(/linking range/);
  expect(p.steps[0].name).toBe("clear");
  expect(p.steps.every((s) => s.lines.every((l) => l.length < 32_000))).toBe(true);
});

test("BlockPos longs are signed 64-bit (as the server prints them)", () => {
  expect(blockPosLong({ x: -23, y: 210, z: 0 })).toBe(-6322191859502n);
  expect(blockPosLong({ x: -23, y: 202, z: -8 })).toBe(-6047313985334n);
  expect(blockPosLong({ x: 2, y: 100, z: 1 })).toBe(549755818084n);
});

test("knobs reject unknown names and bad numbers", () => {
  expect(() => withOverrides(base, "pipez=10")).toThrow(/knobs are/);
  expect(() => withOverrides(base, "pipes=-1")).toThrow();
  expect(withOverrides(base, "everyS=6").actions.everyS).toBe(6);
});
