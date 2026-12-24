# What stands between ATM10 and 10x (2026-12-14)

> **Frozen reference (legacy stack).** Analysis of speeding up a JVM server from outside, before the move to pure Blood. Its numbers and limits are not current targets. Current status: [README](../README.md).

Jon asked for close to 10x less CPU or RAM, changing only the server, in a way that works for every mod, and for the limits that stop it. This page is the measured answer; numbers come from PERF.md and the rows it links.

## Where ATM10's time goes under players (stock, quiet GCP, Super-Heavy: 80 bots, ~5,600 entities)

Profile row: results/20261214-054926-pack-atm10-8.7-heavy-stock-prof.jsonl (async-profiler, every thread).

- Main thread 99% busy, 0.03 TPS. By owner, 95% of main-thread samples are game + loader + JDK code; mods' own code is ~5% (the largest is one mod's swim-air event listener, 3.8%).
- Top self frames are vanilla entity tracking: `ChunkMap$TrackedEntity.updatePlayer` 10.4%, `IdentityHashMap.containsKey/remove/put` 21.4% (the `seenBy` set), `SetFromMap` 3.0%, plus 20% interface/virtual dispatch stubs and ~15% stream/spliterator frames. This is the same loop the agent's tracking patch already rewrites on vanilla and Forge 1.20.1 (0 mismatches, PERF.md).
- G1 concurrent marking threads use 31% of all server CPU: the live heap (6.2 GB used of 8 GB) keeps marking running.
- With 20 bots (Load) ATM10 runs 6.8 TPS, 145 ms main CPU per tick, against vanilla's 19.7 TPS and 50 ms.

## The limits, ranked by how much they block a whole-server 10x

1. The exact-results rule. Skipping a tick that draws a random number, reading a timer, or reordering updates changes later results, so every large published gain that skips or parallelises mod work (Paper's activation range, Async's 5.4x, MCMT) is excluded. Under strict parity, skipping needs proof that a tick did nothing, and parallel ticking needs proof that regions did not touch shared state.
2. Mods co-own the hot code. In ATM10, 4 mods patch `ChunkMap$TrackedEntity` (SecurityCraft, Aether, Ars Nouveau, Balm), 13 patch `ChunkMap`, 48 patch `Entity` (`bun tools/mixins.ts <mods> --grep ...`). A replacement has to keep their hooks running or leave the method stock; the agent checks shape per method at load and the shadow check compares results.
3. One main thread with shared mutable state. Mods assume single-threaded access (energy grids, storage networks, the level's random source), so parallel gains are capped by the core count and by how independent the regions are.
4. The JVM memory model and the mods' code size. Live heap during generation is 2.5-3.3 GB plus 0.74 GB of class metadata for 468 mods (PERF.md experiments, 2026-12-14). 10x less RAM (~0.85 GB) is below vanilla Java's idle footprint; ~2x is reachable (size the heap to the live set, compact headers -8%).
5. Mod code share. Under entity load it is ~5%, so it does not bind; on machine-heavy bases (pipes, farms, machines: the lag ATM10 players report in its issue tracker) it is unmeasured and may dominate.
6. Hardware clock. The cloud machine is 2.2 GHz; a 5 GHz host is ~2x on the single main thread with no code change.

Not limits: the language. Calcite's Rust terrain engine, ported to 1.21.1, ran at Java's speed and 2.6x slower when exact (PERF.md); the JIT already compiles hot loops to native code. The wins are in what the code does, not what it is written in.

## The 10x route under strict parity

1. Tracking on ATM10 (Stage 3.1/3.2): the largest single cost; its floor is ~16,000x below stock.
2. Allocation and GC: streams and boxed sets in the hot loops feed the 31% marking CPU; straight-line code (the density compiler's method) removes both the dispatch stubs and the garbage.
3. Collision and `getEntities` on a spatial grid (about 60 ms per tick in vanilla Super-Heavy).
4. Generic sleep for idle block entities, after a no-op census on a real ATM10 base proves enough of them are idle.
5. Deterministic parallel regions, capped by cores, after a read/write log shows the regions are independent.

Steps 1-3 target the measured 70%+ of the main thread under player load; on that workload 10x is a target, not a hope. Steps 4-5 decide machine-heavy bases.

## Past the limits (2026-12-14)

Jon: "we need to engineer and think past these, as humans were landing spaceships we can deal with optimizing the fuck out of this". Each limit above is a property of how the server is built today, not of the problem. What dissolves each one, and the measurement that decides it:

1. The exact-results rule is narrower than it looked. Vanilla 1.21.1 seeds every `Entity.random` and `Level.random` from `RandomSupport.generateUniqueSeed()` (a counter xor `System.nanoTime()`, read from the srg jar's bytecode), so two vanilla runs of the same world never produce the same entity results. The real contract is "a run vanilla could have produced, at the same odds", which the oracle already checks within eps. Under it, the order between ticks that touch disjoint state is free and each thread may draw from its own random stream; skipping a tick that would draw is still not free (it changes the odds), unless the skipped draws are replaced by sampling the same event times. Terrain stays bit-exact: it is seeded by the world seed.
2. The single thread goes with it. Folia already ticks vanilla in independent regions in production; Block-STM shows optimistic parallel execution that commits in serial order and re-runs conflicts. Work whose writes are proven region-local runs in parallel; everything else stays on a serial lane in today's order, so a mod's unproven shared state fails closed instead of racing. The bound is the share of tick time that is provably local (Stage 5.0, tools/effects, docs/parallel.md).
3. Mixin co-ownership: optimise under the hooks, not over them. The data shapes and the algorithms a hot method calls (the `seenBy` set, block and entity queries) can change while the method and every mod's injection point stay where they are; where a method itself must change, a mod's injected handler is classified as pure or not from its bytecode, and only pure handlers may be skipped on no-op pairs.
4. Idle work becomes provably skippable without a cache: a tick that drew no random number and wrote nothing, over inputs that have not changed since, will do nothing again, so it sleeps until a write lands in what it read (section version counters bumped in `LevelChunkSection.setBlockState`, its own fields). That is a fixed-point proof, decided per tick, for every mod's block entities at once.
5. World queries get data shapes that exit early: per-section counts (fluids, non-full collision shapes, block entities) answer most collision, fluid and scan queries without visiting blocks (Lithium's approach, exact), and entity queries walk a typed grid instead of every entity in range.
6. GC and garbage: generational ZGC (old-generation marking only when needed) and Graal's JIT (partial escape analysis removes the stream and iterator garbage C2 keeps); both are drop-in flags measured first (recipes census-limits, jit-ab).
7. RAM below the "floor": the floor is today's data shapes. Heap sized to the live set (~2x); then the live set itself by kind from a class histogram (Stage 6.0, docs/memory.md): uniform light sections, palettes, duplicate strings and NBT, registries. Whether 10x less RAM exists is decided by that histogram, not assumed.
8. Chunk generation: ATM10 keeps ~3.3 of 16 cores busy (290-437 s CPU over 87-130 s wall). The census profiles every thread to find what serialises it; the compiled fill (bit-identical; measured 1.15-1.21x on the fill in separate JVMs, PERF.md) and a compiled aquifer (38% of what the compiled fill leaves) cut the CPU per chunk. Census step 1 (quiet 8-core Xeon, 1,024 ATM10 chunks in 134 s, 439 CPU-s): noise 26%, JIT compiler threads 21%, decoration 13%, GC 12%, surface rules 6%.
9. Start time: ATM10 takes 151-206 s to boot and its first 1,024 chunks spend 21% of CPU in the JIT compiler threads (census-limits step 1, quiet 8-core VM). The JDK's AOT cache skips NeoForge's class loader, but a process checkpoint does not care which loader defined a class: restore a server checkpointed after mods load and the JIT warms (CRaC or CRIU, Stage 7.0, docs/warmstart.md), refusing when the pack or world differs.

How 10x is reached: serial cuts (tracking, queries, garbage: the measured 70%+ of the Super-Heavy main thread) multiply with parallel regions (cores times the local share). Neither alone gets there; together they do if the local share is above ~80%. Less total CPU comes only from the serial cuts; the parallel part buys TPS and player count.
