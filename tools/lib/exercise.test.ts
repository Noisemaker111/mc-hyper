// Tests for M2 Server Map exercise attribution (tools/map/cost.ts): collapsed frame parsing (--sig and deobf),
// inclusive vs self ms/tick, recursion deduplication, exact descriptor matching, status transitions, and unmapped hotspots.
import { expect, test } from "bun:test";
import type { Row } from "../map/corpus.ts";
import { attachProfileCost, parseCollapsedFrame, parseCollapsedProfile } from "../map/cost.ts";

function sampleRow(overrides: Partial<Row> & { cls: string; method: string; desc: string }): Row {
  const { cls, method, desc, ...rest } = overrides;
  return {
    status: "found",
    finder: "F1",
    shape: "linear-membership-in-loop",
    jar: { sha256: "abc123", file: "example.jar", nested: null, modId: "example", version: "1.0" },
    where: { class: cls, method, desc, pc: 12, shapeHash: "0123456789abcdef" },
    facts: {},
    score: 2,
    ...rest,
  };
}

test("parseCollapsedFrame handles raw --sig slash frames, deobf dot frames, suffixes, and hidden classes", () => {
  expect(parseCollapsedFrame("a/b/Holder.lookup(IIZ)Ljava/lang/Object;_[j]")).toEqual({
    cls: "a/b/Holder",
    method: "lookup",
    desc: "(IIZ)Ljava/lang/Object;",
    raw: "a/b/Holder.lookup(IIZ)Ljava/lang/Object;",
  });
  expect(parseCollapsedFrame("a/b/Holder.lookup(IIZ)Ljava/lang/Object|_[i]")).toEqual({
    cls: "a/b/Holder",
    method: "lookup",
    desc: "(IIZ)Ljava/lang/Object;",
    raw: "a/b/Holder.lookup(IIZ)Ljava/lang/Object|",
  });
  expect(parseCollapsedFrame("a.b.Holder.lookup_[j]")).toEqual({
    cls: "a/b/Holder",
    method: "lookup",
    desc: undefined,
    raw: "a.b.Holder.lookup",
  });
  expect(parseCollapsedFrame("a/b/Holder$$Lambda.0x00007f12.accept(Ljava/lang/Object;)V")).toEqual({
    cls: "a/b/Holder$$Lambda",
    method: "accept",
    desc: "(Ljava/lang/Object;)V",
    raw: "a/b/Holder$$Lambda.0x00007f12.accept(Ljava/lang/Object;)V",
  });
  expect(parseCollapsedFrame("[unknown]")).toBeNull();
});

test("attachProfileCost attributes inclusive/self ms/tick, deduplicates recursion, picks exact overload, and ranks unmapped hotspots", () => {
  const profile = [
    // Exact overload match: (IIZ)I gets 40 samples (mostly inside ArrayList.contains)
    "[Server thread tid=12];a/b/Server.tick()V;a/b/Store.get(IIZ)I_[j];java/util/ArrayList.contains(Ljava/lang/Object;)Z_[j] 35",
    "[Server thread tid=12];a/b/Server.tick()V;a/b/Store.get(IIZ)I_[j] 5",
    // Different overload (I)I gets 3 samples
    "[Server thread tid=12];a/b/Server.tick()V;a/b/Store.get(I)I_[j] 3",
    // Recursive walk: counted once inclusively (20 samples, not 40)
    "[Server thread tid=12];a/b/Server.tick()V;a/b/Graph.walk(I)V;a/b/Graph.walk(I)V;java/util/LinkedList.contains(Ljava/lang/Object;)Z 20",
    // Unmapped hot mod method
    "[Server thread tid=12];a/b/Server.tick()V;c/d/Machine.scanSlots()V 37",
    // Non-server thread ignored by default
    "[Netty Server IO #0 tid=99];a/b/Store.get(IIZ)I_[j] 999",
  ].join("\n");

  const rows: Row[] = [
    sampleRow({ cls: "a/b/Store", method: "get", desc: "(IIZ)I", score: 1 }),
    sampleRow({ cls: "a/b/Store", method: "get", desc: "(I)I", score: 1 }),
    sampleRow({ cls: "a/b/Graph", method: "walk", desc: "(I)V", finder: "F2", shape: "whole-network-walk-per-change", status: "proven" }),
    sampleRow({ cls: "a/b/Cold", method: "never", desc: "()V" }),
  ];

  const report = attachProfileCost(rows, profile, {
    scenario: "lived-in",
    target: "test-pack",
    profile: "results/test.jsonl",
    ticks: 100,
    intervalMs: 1,
    measuredAt: "2026-12-15T00:00:00.000Z",
  });

  expect(report.totalMainSamples).toBe(100);
  expect(report.mainCpuMsPerTick).toBe(1);
  expect(report.measuredCount).toBe(3);
  expect(report.newlyMeasured).toBe(2); // Graph.walk was already "proven", stays "proven"

  // Ranked order: Store.get(IIZ)I (0.4 ms/tick) > Graph.walk (0.2 ms/tick) > Store.get(I)I (0.03 ms/tick)
  expect(report.ranked.map((r) => `${r.where.method}${r.where.desc}`)).toEqual([
    "get(IIZ)I",
    "walk(I)V",
    "get(I)I",
  ]);
  expect(report.ranked[0].status).toBe("measured");
  expect(report.ranked[0].cost).toMatchObject({
    samples: 40,
    selfSamples: 5,
    msPerTick: 0.4,
    selfMsPerTick: 0.05,
    pctMain: 40,
    hotCallee: "java/util/ArrayList.contains",
  });
  expect(report.ranked[1].status).toBe("proven"); // never downgrades proven -> measured
  expect(report.ranked[1].cost?.samples).toBe(20);
  expect(report.ranked[1].cost?.msPerTick).toBe(0.2);

  // Unmapped cold row stays untouched
  const cold = report.rows.find((r) => r.where.class === "a/b/Cold")!;
  expect(cold.status).toBe("found");
  expect(cold.cost).toBeUndefined();

  // Unmapped hotspot Machine.scanSlots surfaces first (37 self samples = 0.37 ms/tick)
  expect(report.unmapped[0]).toMatchObject({
    cls: "c/d/Machine",
    method: "scanSlots",
    selfSamples: 37,
    selfMsPerTick: 0.37,
  });
});

test("parseCollapsedProfile supports deobfuscated dot-path profiles without descriptors", () => {
  const profile = "[Server thread];x.y.Pipe.markDirty_[j];java.util.ArrayList.contains_[j] 12\n";
  const attr = parseCollapsedProfile(profile);
  expect(attr.totalSamples).toBe(12);
  expect(attr.byMethod.get("x/y/Pipe.markDirty")?.inclusive).toBe(12);
  expect(attr.byExact.size).toBe(0);
});

test("exercise.ts CLI attaches collapsed profile costs and writes updated JSONL cleanly", () => {
  const { mkdirSync, rmSync, writeFileSync, readFileSync } = require("node:fs");
  const { join } = require("node:path");
  const { ROOT } = require("./machine.ts");
  const dir = join(ROOT, ".runs", "test-exercise-cli");
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  try {
    const mapIn = join(dir, "in.jsonl");
    const mapOut = join(dir, "out.jsonl");
    const prof = join(dir, "profile.collapsed");
    writeFileSync(mapIn, JSON.stringify(sampleRow({ cls: "a/b/Store", method: "get", desc: "(IIZ)I" })) + "\n");
    writeFileSync(prof, "[Server thread tid=1];a/b/Store.get(IIZ)I_[j];java/util/ArrayList.contains(Ljava/lang/Object;)Z_[j] 25\n");
    const res = Bun.spawnSync([process.execPath, join(ROOT, "tools", "map", "exercise.ts"), mapIn, "--profile", prof, "--ticks", "50", "--scenario", "lived-in", "--target", "test", "--out", mapOut], { cwd: ROOT, stdout: "pipe", stderr: "pipe" });
    expect(res.exitCode).toBe(0);
    const stdout = new TextDecoder().decode(res.stdout);
    expect(stdout).toContain("matched 1 of 1 rows (1 newly measured)");
    expect(stdout).toContain("Store.get@12");
    const written = JSON.parse(readFileSync(mapOut, "utf8").trim()) as Row;
    expect(written.status).toBe("measured");
    expect(written.cost?.msPerTick).toBe(0.5);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
