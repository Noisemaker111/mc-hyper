import { describe, expect, test } from "bun:test";
import { existsSync } from "node:fs";
import { resolve } from "node:path";
import {
  analyzeRecording,
  classifyStack,
  classifyThreadGroup,
  computeStats,
  formatMapReport,
  loadTruthRecording,
  type DropinTruthRecording,
} from "./dropin-map.ts";

describe("dropin-map classifier & stats", () => {
  test("classifies thread groups accurately", () => {
    expect(classifyThreadGroup("Server thread")).toBe("server");
    expect(classifyThreadGroup("Render thread")).toBe("client");
    expect(classifyThreadGroup("GC Thread#3")).toBe("gc");
    expect(classifyThreadGroup("G1 Conc#0")).toBe("gc");
    expect(classifyThreadGroup("C2 CompilerThread0")).toBe("jvm");
    expect(classifyThreadGroup("Worker-Main-7")).toBe("worker");
  });

  test("walks past generic fastutil/JDK helpers to true domain family", () => {
    expect(
      classifyStack("Server thread", "cpu", [
        "it.unimi.dsi.fastutil.longs.Long2ObjectOpenHashMap.get",
        "net.minecraft.world.level.lighting.LayerLightEngine.checkNode",
        "net.minecraft.server.level.ThreadedLevelLightEngine.runUpdate",
      ]),
    ).toBe("lighting");

    expect(
      classifyStack("Render thread", "cpu", [
        "java.util.ArrayList.forEach",
        "net.caffeinemc.mods.sodium.client.render.chunk.compile.ChunkBuilder.build",
      ]),
    ).toBe("chunk-meshing");

    expect(
      classifyStack("Render thread", "native", [
        "org.lwjgl.opengl.GL11C.glDrawElements",
        "com.mojang.blaze3d.systems.RenderSystem.drawElements",
      ]),
    ).toBe("render-draw");

    expect(
      classifyStack("Server thread", "cpu", [
        "java.util.HashMap.get",
        "com.simibubi.create.content.kinetics.base.KineticBlockEntity.tick",
        "net.minecraft.world.level.chunk.LevelChunk$BoundTickingBlockEntity.tick",
      ]),
    ).toBe("block-entity-tick");

    expect(
      classifyStack("Worker-Main-4", "cpu", [
        "net.minecraft.world.level.levelgen.NoiseChunk.compute",
        "net.minecraft.world.level.chunk.status.ChunkStatusTasks.generateNoise",
      ]),
    ).toBe("worldgen-chunks");
  });

  test("computes accurate percentiles and analysis totals", () => {
    const s = computeStats([1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
    expect(s.count).toBe(10);
    expect(s.meanMs).toBeCloseTo(5.5, 5);
    expect(s.maxMs).toBe(10);

    const synthetic: DropinTruthRecording = {
      meta: {
        schemaVersion: 1,
        recordedAtIso: "2026-12-25T00:00:00Z",
        packName: "Synthetic",
        packBase: "ATM10",
        modCount: 1,
        mods: ["test.jar"],
        mcVersion: "1.21.1",
        loader: "neoforge-21.1.268",
        javaVersion: "21.0.13",
        jvmFlags: [],
        hardware: { cpu: "test", gpu: "test", ramGb: 64, os: "windows" },
        bootMs: 1000,
        liveDurationMs: 10000,
        renderDistance: 12,
        simulationDistance: 12,
        resolution: "1280x720",
      },
      ticks: Array.from({ length: 200 }, (_, i) => ({ seq: i + 1, tMs: i * 50, durUs: 20000 })),
      frames: Array.from({ length: 1000 }, (_, i) => ({ seq: i + 1, tMs: i * 10, durUs: 10000 })),
      gcPauses: [{ seq: 1, tMs: 5000, durUs: 25000, name: "G1 Young Generation", action: "end of minor GC", cause: "G1 Evacuation Pause", beforeMb: 2000, afterMb: 800 }],
      safepointCount: 4,
      safepointTotalUs: 30000,
      samples: [
        { thread: "Render thread", threadGroup: "client", kind: "cpu", count: 50, weight: 50, frames: ["net.minecraft.client.renderer.LevelRenderer.renderLevel"] },
        { thread: "Server thread", threadGroup: "server", kind: "cpu", count: 50, weight: 50, frames: ["net.minecraft.world.entity.LivingEntity.tick"] },
      ],
    };

    const a = analyzeRecording(synthetic);
    expect(a.classifiedActivePct).toBe(100);
    expect(a.avgTps).toBeCloseTo(20, 1);
    expect(a.avgFps).toBeCloseTo(100, 1);
    expect(a.gcStats.totalMs).toBeCloseTo(25, 2);
    expect(formatMapReport(a)).toContain("render-draw");
    expect(formatMapReport(a, "entity-tick")).toContain("Family: entity-tick");
  });

  test("real preserved ATM10 truth recording meets >= 95% coverage and loads fast", () => {
    const path = resolve(import.meta.dir, "../../fixtures/dropin-map/atm10-truth.json.gz");
    if (!existsSync(path)) return; // skipped only before recording is generated
    const t0 = performance.now();
    const rec = loadTruthRecording(path);
    const analysis = analyzeRecording(rec);
    const elapsedMs = performance.now() - t0;

    expect(elapsedMs).toBeLessThan(15_000);
    expect(rec.ticks.length).toBeGreaterThan(100);
    expect(rec.frames.length).toBeGreaterThan(100);
    expect(analysis.totalActiveSamples).toBeGreaterThan(500);
    expect(analysis.classifiedActivePct).toBeGreaterThanOrEqual(95);
    expect(analysis.classifiedServerPct).toBeGreaterThanOrEqual(95);
    expect(analysis.classifiedClientPct).toBeGreaterThanOrEqual(95);
  });
});
