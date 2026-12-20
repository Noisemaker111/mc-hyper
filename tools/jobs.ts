// Committed job recipes: what a timed or CI job runs, as data, so nobody writes a new inline `compute -- bash -c` script
// per job (docs/HISTORY.md Stage 0 cause 5). Run one with `bun tools/job.ts <recipe>`, on a quiet machine with
// `compute --need quiet,cpu:16g -- tools/job.sh <recipe>`. Every step is one tool invocation; an A/B is interleaved
// inside its tool (chunks.ts rounds, bench.ts ab), so rows of one job compare with each other (they share MCHYPER_JOB).

export interface Recipe { about: string; steps: string[][]; quiet?: boolean /* timed: run only on a machine to itself */ }

const DENSITY = ["tools/density/run.ts", "--size", "32", "--repeats", "5", "--warmup", "3"];

export const RECIPES: Record<string, Recipe> = {
  // ---- timed jobs (compute --need quiet,cpu:16g -- tools/job.sh <name>) ----
  "chunk-ab": {
    about: "terrain generation, vanilla 1.21.1 vs ATM10 8.7: 1,024 new chunks, 3 interleaved rounds (PERF.md Terrain generation)",
    steps: [["tools/chunks.ts", "--server", "vanilla:1.21.1", "--server", "pack:atm10-8.7", "--chunks", "32", "--rounds", "3"]],
    quiet: true,
  },
  density: {
    about: "density-function router, 32x32 chunks on one pinned core: stock Java vs the compiled router vs Calcite's worldgen (exact 1.21.1 doubles), two interleaved rounds",
    steps: [[...DENSITY], [...DENSITY, "--compiled"], [...DENSITY, "--calcite"], [...DENSITY], [...DENSITY, "--compiled"], [...DENSITY, "--calcite"]],
    quiet: true,
  },
  "density-fill": {
    about: "the whole noise fill, one pinned core, each side in its own JVM (no shared JIT profiles): stock vs the compiled fill with the compiled aquifer vs the compiled fill with stock's aquifer (CompiledFill, CompiledAquifer, bit-identical), interleaved twice",
    steps: [
      [...DENSITY, "--fill", "stock"], [...DENSITY, "--fill", "compiled"], [...DENSITY, "--fill", "compiled", "--aquifer", "stock"],
      [...DENSITY, "--fill", "stock"], [...DENSITY, "--fill", "compiled"], [...DENSITY, "--fill", "compiled", "--aquifer", "stock"],
    ],
    quiet: true,
  },
  "bench-load-heavy": {
    about: "server under protocol bots, stock: vanilla 1.21.1 and ATM10 8.7, Load (20 bots) and Super-Heavy (80 bots, 5,200 entities)",
    steps: [
      ["tools/bench.ts", "run", "--target", "vanilla-1.21.1", "--scenario", "load"],
      ["tools/bench.ts", "run", "--target", "pack:atm10-8.7", "--scenario", "load"],
      ["tools/bench.ts", "run", "--target", "vanilla-1.21.1", "--scenario", "heavy"],
      ["tools/bench.ts", "run", "--target", "pack:atm10-8.7", "--scenario", "heavy"],
    ],
    quiet: true,
  },
  "census-limits": {
    about: "where ATM10 8.7 spends CPU past the limits in docs/limits.md: chunk generation with every thread profiled (why ~3 of 16 cores are busy), Load (20 bots) profiled, then Load stock vs generational ZGC interleaved",
    steps: [
      ["tools/chunks.ts", "--server", "pack:atm10-8.7", "--chunks", "32", "--rounds", "1", "--profile"],
      ["tools/bench.ts", "run", "--target", "pack:atm10-8.7", "--scenario", "load", "--profile", "--tag", "census"],
      ["tools/bench.ts", "ab", "--target", "pack:atm10-8.7", "--scenario", "load", "--repeat", "2", "--b-name", "zgc-gen", "--b-jvm-arg=-XX:+UseZGC", "--b-jvm-arg=-XX:+ZGenerational"],
    ],
    quiet: true,
  },
  "agent-ab": {
    about: "the MC Hyper agent on ATM10 8.7: stock vs -javaagent:build/mc-hyper.jar (native library beside it), Load then Super-Heavy, 3 interleaved repeats each (Stage 3.2)",
    steps: [
      ["tools/agent-build.ts"],
      ["tools/bench.ts", "ab", "--target", "pack:atm10-8.7", "--scenario", "load", "--repeat", "3", "--b-name", "hyper", "--b-agent", "build/mc-hyper.jar"],
      ["tools/bench.ts", "ab", "--target", "pack:atm10-8.7", "--scenario", "heavy", "--repeat", "3", "--b-name", "hyper", "--b-agent", "build/mc-hyper.jar"],
    ],
    quiet: true,
  },
  "atm10-ticks": {
    about: "where an ATM10 8.7 tick goes, stock: Load (20 players) and Super-Heavy (80) profiled on the main thread by stage and by owning mod (mixin handlers count as their mod), vanilla 1.21.1 Load profiled beside them; bring the raw profiles back with --out '.runs/**/profile.deobf.collapsed'",
    steps: [
      ["tools/bench.ts", "run", "--target", "pack:atm10-8.7", "--scenario", "load", "--profile", "--tag", "ticks"],
      ["tools/bench.ts", "run", "--target", "vanilla-1.21.1", "--scenario", "load", "--profile", "--tag", "ticks"],
      ["tools/bench.ts", "run", "--target", "pack:atm10-8.7", "--scenario", "heavy", "--profile", "--tag", "ticks"],
    ],
    quiet: true,
  },
  "map-exercise": {
    about: "Server Map M2: run ATM10 8.7 lived-in base with profiling and attach measured ms/tick to map/atm10-8.7.jsonl rows",
    steps: [
      ["tools/map/exercise.ts", "map/atm10-8.7.jsonl", "--target", "pack:atm10-8.7", "--scenario", "lived-in", "--out", "map/atm10-8.7.jsonl"],
    ],
    quiet: true,
  },
  "map-f1-ab": {
    about: "Server Map M3 A/B: stock vs MC Hyper (G1 + F1 indexed-list map) on ATM10 8.7 lived-in base, 2 interleaved repeats",
    steps: [
      ["tools/agent-build.ts"],
      ["tools/bench.ts", "ab", "--target", "pack:atm10-8.7", "--scenario", "lived-in", "--repeat", "2", "--b-name", "hyper-f1", "--b-agent", "build/mc-hyper.jar=map=map/atm10-8.7.jsonl,mapMode=fixed"],
    ],
    quiet: true,
  },
  "rust-check": { about: "native-check.ts --clippy: pure-Rust workspace check/test/clippy gate (crates/mchyper-*)", steps: [["tools/native-check.ts", "--clippy"]] },
};
RECIPES.unit = { about: "bun test tools/lib: the Stage 0 incidents replayed against real processes, and a lint per bug class", steps: [["test", "tools/lib"]] };
