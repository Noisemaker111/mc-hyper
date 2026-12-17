// parity-diff: first-divergence reporting, eps/NaN/Infinity handling, crate hints, golden guard, negative control.
import { test, expect, beforeAll, afterAll } from "bun:test";
import { readFileSync, mkdtempSync, writeFileSync, rmSync } from "node:fs";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { ROOT } from "./machine.ts";
import { diffTraces, checkGoldenGuard, negativeControl, type Trace } from "../parity-diff.ts";

const fixture = JSON.parse(readFileSync(join(ROOT, "fixtures", "golden", "sample-tick-v1.json"), "utf8")) as Trace;
const clone = (t: Trace): Trace => JSON.parse(JSON.stringify(t)) as Trace;

const traceWith = (mut: (t: Trace) => void): Trace => {
  const t = clone(fixture);
  mut(t);
  return t;
};

test("golden fixture: identical traces are SAME, self-diff is SAME", () => {
  const r = diffTraces(fixture, clone(fixture));
  expect(r.same).toBe(true);
  expect(r.status).toBe("SAME");
  expect(r.crate).toBeNull();
  expect(r.ticksCompared).toBe(fixture.ticks!.length);
});

test("first diverging tick only: earliest tick wins even when later ticks also diverge", () => {
  const actual = traceWith((t) => {
    t.ticks![1]!.entities![0].pos[0] += 10;
    t.ticks![0]!.blocks!["0,64,0"] = "minecraft:dirt";
  });
  const r = diffTraces(fixture, actual);
  expect(r.same).toBe(false);
  expect(r.tick).toBe(0);
  expect(r.divergingTick).toBe(0);
  expect(r.field).toBe("blocks.0,64,0");
  expect(r.crate).toBe("mchyper-world");
  expect(r.crateHint).toBe("mchyper-world");
  expect(r.expected).toBe("minecraft:stone");
  expect(r.actual).toBe("minecraft:dirt");
});

test("ticks are compared in ascending tick order regardless of array order", () => {
  const actual = traceWith((t) => {
    t.ticks!.reverse();
    t.ticks![0]!.rngDraws![0] = 999;
  });
  const r = diffTraces(fixture, actual);
  expect(r.same).toBe(false);
  expect(r.tick).toBe(1);
  expect(r.field).toBe("rngDraws[0]");
  expect(r.crate).toBe("mchyper-core");
});

test("pos epsilon: within posEps passes, beyond diverges, opts.eps overrides both", () => {
  const within = traceWith((t) => { t.ticks![0]!.entities![0].pos[0] += 5e-7; });
  expect(diffTraces(fixture, within).same).toBe(true);
  const beyond = traceWith((t) => { t.ticks![0]!.entities![0].pos[0] += 2e-6; });
  const r = diffTraces(fixture, beyond);
  expect(r.same).toBe(false);
  expect(r.field).toContain("pos[0]");
  expect(r.crate).toBe("mchyper-world");
  expect(r.delta).toBeCloseTo(2e-6, 9);
  expect(diffTraces(fixture, beyond, { eps: 1e-3 }).same).toBe(true);
  expect(diffTraces(fixture, beyond, { posEps: 1e-3 }).same).toBe(true);
  expect(diffTraces(fixture, beyond, { velEps: 1e-3 }).same).toBe(false);
});

test("vel epsilon is separate from pos epsilon", () => {
  const actual = traceWith((t) => { t.ticks![0]!.entities![1].vel[0] += 5e-6; });
  const r = diffTraces(fixture, actual);
  expect(r.same).toBe(false);
  expect(r.field).toContain("vel[0]");
  expect(diffTraces(fixture, actual, { velEps: 1e-3 }).same).toBe(true);
  expect(diffTraces(fixture, actual, { posEps: 1e-3 }).same).toBe(false);
});

test("NaN diverges against NaN and against finite; Infinity only equals itself", () => {
  const nanPos = traceWith((t) => { t.ticks![0]!.entities![0].pos[1] = NaN; });
  const nanPos2 = traceWith((t) => { t.ticks![0]!.entities![0].pos[1] = NaN; });
  expect(diffTraces(nanPos, nanPos2).same).toBe(false);
  expect(diffTraces(fixture, nanPos).same).toBe(false);
  const nanRng = traceWith((t) => { t.ticks![0]!.rngDraws![0] = NaN; });
  expect(diffTraces(fixture, nanRng).field).toBe("rngDraws[0]");
  const infA = traceWith((t) => { t.ticks![0]!.entities![0].pos[0] = Infinity; });
  const infB = traceWith((t) => { t.ticks![0]!.entities![0].pos[0] = Infinity; });
  expect(diffTraces(infA, infB).same).toBe(true);
  expect(diffTraces(fixture, infA).same).toBe(false);
  const negInf = traceWith((t) => { t.ticks![0]!.entities![0].pos[0] = -Infinity; });
  expect(diffTraces(infA, negInf).same).toBe(false);
});

test("missing and extra entities and blocks diverge with the owning field", () => {
  const missingEnt = traceWith((t) => { t.ticks![0]!.entities = t.ticks![0]!.entities.filter((e: any) => e.id !== "e2"); });
  let r = diffTraces(fixture, missingEnt);
  expect(r.same).toBe(false);
  expect(r.field).toBe("entities.e2");
  expect(r.crate).toBe("mchyper-world");

  const extraEnt = traceWith((t) => { t.ticks![0]!.entities.push({ id: "e9", kind: "pig", pos: [0, 0, 0], vel: [0, 0, 0] }); });
  r = diffTraces(fixture, extraEnt);
  expect(r.same).toBe(false);
  expect(r.field).toBe("entities.e9");

  const missingBlock = traceWith((t) => { delete t.ticks![0]!.blocks!["1,64,0"]; });
  r = diffTraces(fixture, missingBlock);
  expect(r.same).toBe(false);
  expect(r.field).toBe("blocks.1,64,0");

  const extraBlock = traceWith((t) => { t.ticks![0]!.blocks!["9,64,9"] = "minecraft:stone"; });
  r = diffTraces(fixture, extraBlock);
  expect(r.same).toBe(false);
  expect(r.field).toBe("blocks.9,64,9");
  expect(r.expected).toBeUndefined();
  expect(r.actual).toBe("minecraft:stone");
});

test("packet reordering and packet count diverge (order matters)", () => {
  const reordered = traceWith((t) => { t.ticks![0]!.packets.reverse(); });
  let r = diffTraces(fixture, reordered);
  expect(r.same).toBe(false);
  expect(r.tick).toBe(0);
  expect(r.field).toContain("packets[0]");
  expect(r.crate).toBe("mchyper-proto");

  const short = traceWith((t) => { t.ticks![0]!.packets.pop(); });
  r = diffTraces(fixture, short);
  expect(r.same).toBe(false);
  expect(r.field).toBe("packets.length");
  expect(r.crate).toBe("mchyper-proto");
});

test("rng divergence hints mchyper-core; schema mismatch diverges", () => {
  const rng = traceWith((t) => { t.ticks![1]!.rngDraws![0] += 1; });
  const r = diffTraces(fixture, rng);
  expect(r.field).toBe("rngDraws[0]");
  expect(r.crate).toBe("mchyper-core");

  const badSchema = traceWith((t) => { t.schema = "mchyper-trace-v999"; });
  const rs = diffTraces(fixture, badSchema);
  expect(rs.same).toBe(false);
  expect(rs.field).toBe("schema");
  expect(rs.crate).toBe("mchyper-core");
});

test("deterministic sorting: entity/block order and key order do not matter", () => {
  const shuffled = traceWith((t) => {
    t.ticks![0]!.entities.reverse();
    const b = t.ticks![0]!.blocks!;
    t.ticks![0]!.blocks = Object.fromEntries(Object.entries(b).reverse());
    const e = t.ticks![0]!.entities![0];
    t.ticks![0]!.entities![0] = { vel: e.vel, pos: e.pos, kind: e.kind, id: e.id };
  });
  expect(diffTraces(fixture, shuffled).same).toBe(true);
});

test("array-form blocks and record-form entities compare equal to canonical forms", () => {
  const alt: Trace = {
    schema: "mchyper-trace-v1",
    tolerance: { posEps: 1e-6, velEps: 1e-6 },
    ticks: [
      {
        tick: 0,
        blocks: [
          { x: 0, y: 64, z: 0, state: "minecraft:stone" },
          { pos: [1, 64, 0], state: "minecraft:air" },
          { key: "0,65,0", state: "minecraft:oak_log" },
        ],
        entities: {
          e1: { id: "e1", kind: "pig", pos: [0.5, 64, 0.5], vel: [0, 0, 0] },
          e2: { id: "e2", kind: "item", pos: [2.25, 64.5, 0.5], vel: [0.1, 0, -0.05] },
        },
        packets: fixture.ticks![0]!.packets,
        rngDraws: fixture.ticks![0]!.rngDraws,
      },
      clone(fixture).ticks![1]!,
    ],
  };
  expect(diffTraces(fixture, alt).same).toBe(true);
});

test("missing tick diverges; negative control detects a planted bug", () => {
  const missingTick = traceWith((t) => { t.ticks!.pop(); });
  const r = diffTraces(fixture, missingTick);
  expect(r.same).toBe(false);
  expect(r.tick).toBe(1);

  const broken = traceWith((t) => { t.ticks![0]!.entities![0].pos[0] += 5; });
  const nc = negativeControl(fixture, broken);
  expect(nc.same).toBe(false);
  expect(negativeControl(fixture, clone(fixture)).same).toBe(true);
});

test("checkGoldenGuard: golden+implementation in one change set is violated, either alone is ok", () => {
  expect(checkGoldenGuard(["fixtures/golden/sample-tick-v1.json"]).violated).toBe(false);
  expect(checkGoldenGuard(["crates/mchyper-world/src/lib.rs"]).violated).toBe(false);
  expect(checkGoldenGuard(["native/mchyper/src/lib.rs"]).ok).toBe(true);
  expect(checkGoldenGuard(["tools/lib/machine.ts"]).violated).toBe(false);
  expect(checkGoldenGuard([]).violated).toBe(false);

  let r = checkGoldenGuard(["fixtures/golden/README.md", "native/mchyper/src/lib.rs"]);
  expect(r.violated).toBe(true);
  expect(r.ok).toBe(false);
  expect(r.goldenFiles).toEqual(["fixtures/golden/README.md"]);
  expect(r.implementationFiles).toEqual(["native/mchyper/src/lib.rs"]);

  r = checkGoldenGuard(["./tools/parity-diff.ts", "./crates/mchyper-core/src/lib.rs"]);
  expect(r.violated).toBe(true);

  r = checkGoldenGuard(["tools/parity-diff.ts", "fixtures/golden/sample-tick-v1.json"]);
  expect(r.violated).toBe(false);

  r = checkGoldenGuard(["fixtures\\golden\\sample-tick-v1.json", "native\\x.rs"]);
  expect(r.violated).toBe(true);
});

let dir: string;
const runCli = (args: string[]) => Bun.spawnSync([process.execPath, join(ROOT, "tools", "parity-diff.ts"), ...args], { stdout: "pipe", stderr: "pipe" });
const out = (r: ReturnType<typeof runCli>) => new TextDecoder().decode(r.stdout);

beforeAll(() => {
  dir = mkdtempSync(join(tmpdir(), "parity-diff-"));
  writeFileSync(join(dir, "same.json"), JSON.stringify(fixture));
  const broken = traceWith((t) => { t.ticks![0]!.entities![0].pos[0] += 5; });
  writeFileSync(join(dir, "broken.json"), JSON.stringify(broken));
});
afterAll(() => rmSync(dir, { recursive: true, force: true }));

test("CLI: SAME exits 0, DIVERGED exits 1 with <=1KB first-divergence output", () => {
  let r = runCli([join(dir, "same.json"), join(dir, "same.json")]);
  expect(r.exitCode).toBe(0);
  expect(out(r)).toContain("SAME");
  expect(out(r).length).toBeLessThanOrEqual(1024);

  r = runCli([join(dir, "same.json"), join(dir, "broken.json")]);
  expect(r.exitCode).toBe(1);
  const text = out(r);
  expect(text).toContain("DIVERGED");
  expect(text).toContain("tick=0");
  expect(text).toContain("mchyper-world");
  expect(text.length).toBeLessThanOrEqual(1024);
});

test("CLI: --golden <expected> <actual> works like the two-positional form", () => {
  let r = runCli(["--golden", join(dir, "same.json"), join(dir, "same.json")]);
  expect(r.exitCode).toBe(0);
  expect(out(r)).toContain("SAME");

  r = runCli(["--golden", join(dir, "same.json"), join(dir, "broken.json")]);
  expect(r.exitCode).toBe(1);
  expect(out(r)).toContain("DIVERGED");
  expect(out(r)).toContain("tick=0");

  r = runCli([`--golden=${join(dir, "same.json")}`, join(dir, "same.json")]);
  expect(r.exitCode).toBe(0);

  r = runCli(["--golden", join(dir, "same.json")]);
  expect(r.exitCode).toBe(2);
  r = runCli(["--golden"]);
  expect(r.exitCode).toBe(2);
});

test("CLI: --json output parses and --eps widens tolerance", () => {
  const near = traceWith((t) => { t.ticks![0]!.entities![0].pos[0] += 2e-6; });
  writeFileSync(join(dir, "near.json"), JSON.stringify(near));
  let r = runCli([join(dir, "same.json"), join(dir, "near.json"), "--json"]);
  expect(r.exitCode).toBe(1);
  const parsed = JSON.parse(out(r).trim());
  expect(parsed.status).toBe("DIVERGED");
  expect(parsed.tick).toBe(0);
  expect(parsed.crate).toBe("mchyper-world");

  r = runCli([join(dir, "same.json"), join(dir, "near.json"), "--eps", "0.001"]);
  expect(r.exitCode).toBe(0);
  expect(out(r)).toContain("SAME");
});

test("CLI: --negative-control exits 0 only when the broken trace actually diverges", () => {
  let r = runCli(["--negative-control", join(dir, "same.json"), join(dir, "broken.json")]);
  expect(r.exitCode).toBe(0);
  r = runCli(["--negative-control", join(dir, "same.json"), join(dir, "same.json")]);
  expect(r.exitCode).toBe(1);
});

test("CLI: --check-guard with an empty range exits 0", () => {
  const r = runCli(["--check-guard", "HEAD..HEAD"]);
  expect(r.exitCode).toBe(0);
  expect(out(r)).toContain("guard ok");
});
