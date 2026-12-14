# What stands between ATM10 and 10x (2026-12-14)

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
