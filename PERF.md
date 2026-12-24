# MC Hyper performance ledger

> **Frozen reference (legacy stack).** This ledger measures the stopped Rust server and Java `agent/`, not the pure-Blood stack. Commands here are not the current workflow. Current status: [README](README.md) and [scoreboard](scoreboard.md).

## NeoForge constructor interpreter, 2026-12-20

Workload: ATM10 server copy, `--serve --pack` with `MCHYPER_CONSTRUCT_ONLY=integrateddynamics,cataclysm,chipped,draconicevolution,justdirethings,ae2` (10 entrypoints with predecessors) and `MCHYPER_PROFILE_METHODS=15`, iterate build, Windows. Compare receipts with `bun tools/construction-diff.ts BEFORE AFTER`; it exits 3 on any outcome or failure-detail change.

| Change | Before | After | Evidence |
| --- | --- | --- | --- |
| 10 constructors, same inputs | 548,979 ms | 18,501 ms | 29.7×, 0 outcome changes (`profile-1` vs `profile-2`) |
| Integrated Dynamics alone | 255,238 ms | 11,996 ms | same `step limit exceeded` outcome (`id-1`) |
| `String.isLatin1` self time, Chipped | 183.5 µs/call | 19.9 µs/call | 17,169 calls in both |
| `CharMatcher.indexIn` self time | 26–44 ms/call | 0.18–0.57 ms/call | same call counts |
| Chipped block suppliers after construction | ~3,900 ms each (5,729 ≈ 6 h) | 4,341 ms for all 5,729 | `materialize-2` vs `materialize-4` |

Causes, all shared runtime code: mapping a receiver's heap class id back to its name scanned every class id (O(loaded classes) per virtual dispatch, and the table grows as classes load); each interpreted call cloned the defining class's constant pool, bootstrap methods and bytecode; shim and static-field-shim misses scanned every registered key; defining a class scanned all siblings under its superclass (quadratic for `Object`); a class whose initializer failed was re-run on every use instead of staying erroneous (JVMS 5.5), so each Chipped supplier re-ran `ModBlocks.<clinit>` to the 5M step budget. Budget failures are retried only with more step or depth headroom.

Microbenchmark, seconds instead of a pack: `cargo run --profile iterate -p mchyper-server --example call_overhead -- CALLS PADDING` runs `fixtures/bench/CallBench` loops on a session-like loader (`MCHYPER_PROFILE_METHODS=N` adds per-method rows). Old commit `0af0f8b` vs new, 20,000 calls, checksums equal:

| Loop | Old | New |
| --- | --- | --- |
| static calls | 1.5–1.7 µs | 1.6–3.2 µs (noise, machine at ~80% load) |
| virtual calls | 4.0–4.1 µs | 4.1–6.6 µs (noise) |
| `String.codePointAt` | 191–217 µs | 38–42 µs |
| define 20,000 classes | 475 ms | 85–145 ms; 200,000 in 946 ms (old did not finish in 120 s) |

This microbenchmark does not reach the class-id scan (its receivers resolve before it); the pack receipts above carry that proof. Remaining per-call gap: `String.value` on host strings allocates a new byte array on every read, and a trivial interpreted call still costs 1.5–5 µs. Build old and new benchmarks in separate target directories: Cargo hashes workspace crates by relative path, so a shared directory overwrites one checkout's artifacts with the other's.

## Feedback on save, 2026-12-19

Use [edit checks](docs/edit-check.md) to separate binding mistakes, syntax errors, failed tests and missing infrastructure. A warm run on the Windows checkout scanned 142 class IDs and 654 literal Java bindings in 13 ms. Including syntax checks on the large shim file, the first test launched after 537 ms. This is time to start testing. A changed Rust library still requires compilation.

One edited Bun test used to select an unrelated process-lifecycle suite by suffix. The broad command took 36.1 s including Compute. Passing the exact path took 1.75 s and ran the same intended assertion. The unrelated suite still runs when selected directly. The combined tool, focused test and JVM library check took 47.7 s before and 11.8 s after. Machine selection and build state can change those timings.

Controls cover repeated direct writes and atomic replacements, overlapping edits, a changed failure on retry and a run reporting no tests. Rapid file events were unreliable with Bun on Linux. A persistent Node listener observed all 120 saves in each Windows and Linux stress run. Wait for its exit before removing temporary directories on Windows.

## Constructor regression review, 2026-12-19

Five saved follow-ups took 0.658 s as separate CLI invocations and 0.162 s in one batch on Windows. The two interleaved trials ran single, batch, batch, single. Both batches matched the separate JSON reports for all five runs, including caller identities and missing registry entries. This measures local evidence review, including process launch. It excludes Rust builds, executing constructors and the time an agent takes to read the output.

Run `bun run constructor-loop BASE FULL CHECK1 CHECK2` from the server checkout. Use two complete constructor captures for BASE and FULL. Supply follow-ups in any order. For example, the local test used `constructors-hHWUQJ` and `constructors-nwXDao` as inputs, then `U8vUmV`, `vmA95n`, `hrIpw5`, `WiE3oL` and `RQb0ZC` with the same prefix under `.runs`. Add `--json NEW_FILE` for all details. The command checks the saved manifests, counts and caller identities. It distinguishes untested callers from recoveries and labels changes to execution settings. A return can still be missing registrations.

To execute a new comparison on trusted inputs, use `bun run constructor-loop BASE FULL --replay DEMAND`. Add `--match TEXT` to narrow the current failure signatures. This invokes the existing pack runner once with FULL's execution settings and includes other callers matching those signatures as controls. A missing write with no remaining error needs a complete replay. The ordinary review path reads saved results without opening game archives.

In the three hours ending at 21:32 UTC, seven complete startup comparisons started and finished. Their internal timers totaled 1,030 s. The Rust tests accounted for 916 s, Cargo for 93 s and the remaining work for about 21 s. The main opportunity is to run fewer full comparisons between related edits. Use focused groups first, then check a complete population for regressions before accepting the batch.

## Compiled compatibility tooling, 2026-12-18

24 verified server path requests took 13.27 s individually and 0.520 s in one batch on Windows. Client requests took 16.81 s and 0.606 s. This measures planning against an existing pinned 1.21.1 run, including a fresh graph per batch. It excludes fixture generation, compilation and gameplay.

Run `bun tools/api-bench.ts RUN SIDE` for each side. It selects 24 different real handler roots with declared callees and compares serialized route, binding and plan hashes. It records wall time, CPU seconds, peak process memory, table bytes and output bytes in `api-bench.jsonl`. The workers use separate processes. The individual worker issues the same requests sequentially using the single-request API.

| Stage | Individual | Batch | Evidence |
| --- | --- | --- | --- |
| Server plans | 13.27 s, 16.69 CPU s | 0.520 s, 0.515 CPU s | 69,722 identical bytes, 25.5× |
| Client plans | 16.81 s, 20.14 CPU s | 0.606 s, 0.687 CPU s | 66,746 identical bytes, 27.8× |

A verified batch must hash both tables and the jar. Rebuilding the graph per request was a choice. Reading each table once reduces the server table input from 2,647,137,288 to 110,297,387 bytes and the client from 3,418,502,928 to 142,437,622. One graph read is the floor for this design. These are logical input bytes, independent of OS caching.

The separate `bun tools/api-demand.ts JAR_DIRECTORY` scan of 494 copied jars took 65.94 s cold and 4.44 s to verify the unchanged inputs and outputs. The comparison includes Cargo and JDK startup. The second run avoided extraction and aggregation. A changed archive requires resolving the combined hierarchy again. The warm time does not apply to changed inputs. No game or loader started.

## Game benchmarks

The number Jon feels: **server tick time (MSPT p95/p99) under real load**, with TPS held at 20 and zero parity differences. Secondary: RAM, GC pause ms, CPU-seconds per tick, chunk-send latency to a moving player, bytes on the wire.

`bun tools/bench.ts` writes one JSONL line per stage per run under `results/`; `bun tools/bench.ts report` prints the latest run and its diff against the previous one.

## Hardware (build host, measured 2026-12-10)

Xeon E3-1270 v6: 4 cores / 8 threads, 3.8–4.2 GHz, AVX2 + FMA (no AVX-512), 8 MB L3, DDR4 dual channel (~38 GB/s peak), 62 GiB RAM, Linux 6.8 with io_uring enabled (`io_uring_disabled=0`). Shared with live ARK servers, so every A/B is interleaved and reports the box's load next to it. Peak AVX2 FMA: 2 × 8 fp32 × 2 = 32 FLOP/cycle/core, about 134 GFLOP/s per core.

## Floor table

Floors are computed from the hardware numbers above for the Super-Heavy scenario (100 players, 5,000 entities, view distance 10). "Stock now" is main-thread CPU ms per tick from async-profiler (itimer, 1 ms) on stock vanilla 1.21.1 Super-Heavy: 80 moving bots, 5,200 summoned mobs plus natural spawns (~5,950 entities), [results/20261210-054645-vanilla-1.21.1-heavy-stock-prof.jsonl](results/20261210-054645-vanilla-1.21.1-heavy-stock-prof.jsonl). The box had ~3 cores of other load during that run (recorded in the file); a quiet-box rerun with repeats and Forge 1.20.1 + 31 mods follow.

**Read this first: vanilla MSPT hides two thirds of the work.** The game's own MSPT (`tickTimesNanos`, which bench reads by structure) times `tickServer` only. Packet handlers run on the main thread *between* ticks (`waitUntilNextTick → runAllTasks`), and in 1.21.1 every player move packet runs `ServerGamePacketListenerImpl.handleMovePlayer → ServerChunkCache.move → ChunkMap.move`, which loops over **every tracked entity** (`TrackedEntity.updatePlayer`). Cost = move packets × entities: 80 players × 20 packets/s × ~6,000 entities ≈ 9.6M pair checks/s. That is 318 of the 484 ms/tick of main-thread CPU, while the in-tick tracker sweep `ChunkMap.tick` is 3 ms/tick. So MSPT avg reads 161 ms while 1.87 TPS means 535 ms of wall time per tick. bench reports `wallMsPerTick` (= 1000/TPS when behind) and `mainCpuMsPerTick` next to MSPT, and the profile labels between-tick stages; judge on those.

| stage (per tick unless noted) | work that cannot be skipped | floor | stock now (vanilla 1.21.1 Super-Heavy) | gap × |
| --- | --- | --- | --- | --- |
| whole tick | sum of the rows below | ~1 ms (est.) | 484 ms main CPU (161 in-tick + 323 between ticks); 535 ms wall, 1.87 TPS | ~480× |
| entity movement + collision broadphase | 5,000 AABBs (6 doubles, 48 B each, 240 KB, fits L3) against a spatial grid, ~20 neighbours each = 100k box tests, 4 f64 lanes per AVX2 op (Minecraft uses double) | ~10–30 µs | 34.3 ms movement + block collision, 18.0 ms `getEntities` lookups, 9.4 ms fluid / inside-block checks, 0.4 ms entity push | ~2,000× |
| entity tracking / relevancy | 100 players × 5,000 entities = 500k distance tests, 4 f64 lanes per op | ~20 µs | **318 ms between ticks** (`ChunkMap.move` per move packet × all entities, ~760 ns/pair incl. `getEffectiveRange` passenger streams and `seenBy` IdentityHashMap ops) + 3 ms in-tick `ChunkMap.tick` | ~16,000× |
| entity AI / pathfinding | mob logic; mostly branchy Java, cannot be vectorised safely | to measure | 24.8 ms brain AI (villagers), 15.5 ms goal selectors, 6.6 ms pathfinding, 16.4 ms other entity code (entity ticking total 127 ms) | — |
| chunk send compression (Netty threads: lowers CPU and chunk latency, MSPT only if the tick waits on it) | 100 players × new chunks per tick when moving; libdeflate level 6 ~2–3× zlib throughput on whole buffers | bytes ÷ ~300 MB/s/core | at 1.87 TPS only 15 chunks/s reach the bots; needs the quiet rerun and the Load scenario | — |
| network I/O | ~100 sockets × ~20–40 packets/tick; one batched `io_uring` submit per tick vs one syscall per flush | ~10–50 µs | off the main thread: Netty epoll threads 84 ms CPU per tick (28% of a core) for 1.1 MB/s to 80 bots; on-thread packet handling 8 ms | — |
| lighting, fluids, random ticks | loaded chunks × sections; skip unchanged sections | to measure | 9.2 ms chunk tick (spawning + random ticks), 0.7 ms lighting, 0.1 ms scheduled ticks | — |
| region/NBT save | dirty chunks only, off the main thread | 0 on the tick | not seen in the 60 s window (autosave every 5 min) | — |
| GC | allocation rate × pause model; off-heap hot state removes the churn | ~0 ms pauses (ZGC/Shenandoah or no churn) | G1, 6 GB heap: 325 ms of pauses per minute, max 23 ms | — |

## Stock baselines

One row per target × scenario, stock server, bots on the same box in their own cgroup (server 4 cores, bots 1.5). Main CPU and wall are per tick; MSPT is the game's own number (in-tick only, see above). "Other CPU" is what the rest of the box used during the window. Repeats add a ± spread when they land.

| target | scenario | TPS | main CPU ms/tick | wall ms/tick | MSPT avg / p99 | GC ms/min (max) | Netty CPU % | bots CPU % | RTT p50 ms | other CPU % | JSONL |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| vanilla 1.21.1 | Super-Heavy (80 bots, ~5,900 entities), 3 repeats | 1.92 (1.78–2.00) | 520 (494–556) | 523 (500–561) | 158 (149–164) / 225 (192–251) | 303 (max 54) | 27.7 (26.9–28.6), kernel 4.6 | 6.9 | 2,987 | 132–416 | [1](results/20261210-072508-vanilla-1.21.1-heavy-stock.jsonl) [2](results/20261210-074745-vanilla-1.21.1-heavy-stock.jsonl) [3](results/20261210-075146-vanilla-1.21.1-heavy-stock.jsonl) [prof](results/20261210-054645-vanilla-1.21.1-heavy-stock-prof.jsonl) |
| Forge 1.20.1 + 31 mod jars | Super-Heavy (80 bots, ~6,100 entities), 3 repeats | 1.02 (0.91–1.12) | 953 (859–1,059) | 983 (889–1,101) | 520 (507–544) / 854 (713–965) | 416 (max 144) | 66.4 (59.1–73.2), **kernel 41.3** | 26.0 | 4,394 | 198–378 | [1](results/20261210-075944-forge-1.20.1-heavy-stock.jsonl) [2](results/20261210-080619-forge-1.20.1-heavy-stock.jsonl) [3](results/20261210-081639-forge-1.20.1-heavy-stock.jsonl) [prof](results/20261210-064655-forge-1.20.1-heavy-stock-prof.jsonl) |
| vanilla 1.21.1 | Load (20 bots, ~890 entities), profiled | 20.0 | 40.1 | 49.5 (idle wait) | 33.6 / 51.0 | 505 (71) | 45.5, kernel 2.8 | 7.0 (0.35 per bot) | 10.9 | 124 | [prof](results/20261210-082453-vanilla-1.21.1-load-stock-prof.jsonl) |
| Forge 1.20.1 + 31 mod jars | Load (20 bots, ~1,030 entities), profiled | **12.7** | 78.8 | 78.7 | 65.1 / 401 | 235 (64) | 31.3, kernel 9.9 | 8.4 (0.42 per bot) | 34.4 | 188 | [prof](results/20261210-083016-forge-1.20.1-load-stock-prof.jsonl) |
| vanilla 1.21.1 | Idle (no players, 12 entities), profiled | 20.0 | 3.5 (3.1 of it parked waiting) | 50.0 | 0.20 / 0.51 | 0 | 0 | — | — | 166 | [prof](results/20261210-084430-vanilla-1.21.1-idle-stock-prof.jsonl) |
| Forge 1.20.1 + 31 mod jars | Idle (no players, 157 entities), profiled | 20.0 | 5.3 (1.6 parked) | 50.0 | 1.14 / 2.44 | 0 | 0 | — | — | 94 | [prof](results/20261210-084846-forge-1.20.1-idle-stock-prof.jsonl) |
| vanilla 1.21.1 | Farm (32 pens × 150 animals in 3×3, 20 bots, ~4,950 entities), profiled | 2.54 | 392 (`getEntities` 122: 51% from `Entity.collide`, 47.5% from `pushEntities`) | 393 | 237 / 277 | 139 (14) | 16.9, kernel 2.0 | 2.9 | 1,685 | 88 | [prof](results/20261210-085349-vanilla-1.21.1-farm-stock-prof.jsonl) |

Idle memory: vanilla 852 MB RSS (345 MB heap used), Forge + mods 5,076 MB RSS (2,138 MB heap used) and 28% of a core with nobody online.

Forge with mods does not hold 20 TPS even at Load: 20 players and ~1,000 entities cost 78.8 ms of main-thread CPU per tick (entity ticking 33, chunk tick 8, between-tick tracking 7.5), against vanilla's 40 ms for the same scenario. Chunk latency (`chunkLatMs`) in runs before commit 3c61222 is wrong (the bot timed re-sent chunks from their first entry a lap earlier), so no table uses it yet.

Forge Super-Heavy profile (main thread, ms/tick): entity ticking 414 (movement + collision 116, goal selectors 82, `getEntities` 53, brains 39, pathfinding 33), between-tick tracking 228, chunk tick 16, chunk sending 15. Code in the mods' own packages is only ~4% of samples (Mixin-merged code counts as the game's), and itable/vtable stubs are 17%: the same hot loops as vanilla, made ~3× heavier by more entity types and deeper call chains, not a few slow mods.

## ATM10 under players (quiet GCP e2-standard-8, Intel Xeon 2.20 GHz, 2026-12-14)

`bun tools/bench.ts run --target pack:atm10-8.7=<ServerFiles-8.7.zip> --scenario load|heavy`, stock, its own JVM args; vanilla 1.21.1 in the same job. Rows: results/20261214-04*-pack-atm10-8.7-*-stock.jsonl and 20261214-0*-vanilla-1.21.1-*-stock.jsonl.

| scenario | server | TPS | MSPT avg (p99) | main CPU ms/tick | heap used p50 | chunks/s to bots |
| --- | --- | --- | --- | --- | --- | --- |
| Load (20 bots) | ATM10 x3 | 6.7-6.9 | 103-106 (151-169) | 145-149 | 4.3-4.7 GB | 103-107 |
| Load (20 bots) | vanilla 1.21.1 | 19.7 | 42 (55) | 50 | 2.2 GB | 253 |
| Super-Heavy (80 bots, ~5,700 entities) | ATM10 x3 | 0.02 | 1,990-2,420 | (tick probe overruns) | 6.1-6.2 GB | 1.4-5.6 |
| Super-Heavy | vanilla 1.21.1 | 1.66 | 225 (281) | 600 | 2.2 GB | 8.2 |

Reading: with only 20 players ATM10 already runs at a third of full speed (2.5x vanilla's MSPT); under Super-Heavy it collapses to 0.02 TPS (vanilla holds 1.7). The tick profile under Super-Heavy (where the time goes, split into replaceable vanilla code, mixin-patched vanilla code and mod code) is the next measurement.

## Terrain generation (Calcite's chunk test)

`bun tools/chunks.ts`: brand-new world, seed 12345, normal terrain with structures, `forceload add` over 32 × 32 chunks, timed until every chunk answers `execute if loaded` (checks typed on the console in batches every 250 ms, as Calcite's `tools/bench-chunks.sh` does). CPU is the server's cgroup CPU over the generation window; peak is the cgroup's memory peak for the whole run (start-up included). Rows in `results/chunks-2026-12-13.jsonl`. Calcite's site: vanilla 14.2 s / Calcite 4.4 s on an i5-8500 (6 cores, 3.0 GHz).

| server | how | rounds | 1,024 chunks | CPU | peak memory | start-up |
| --- | --- | --- | --- | --- | --- | --- |
| vanilla 26.4 (-Xmx4G) | **quiet sandbox**, chunks.ts, all five interleaved | 3 | 18.58 / 18.87 / 19.36 s | 103–106 s | 1.16–1.34 GB | 13.2–13.9 s |
| Calcite 26.4 beta 4 | quiet sandbox | 3 | 5.96 / 5.86 / 6.11 s | 25–27 s | 0.30–0.31 GB | 1.1–1.2 s |
| vanilla 1.21.1 (-Xmx4G) | quiet sandbox | 3 | 37.74 / 37.52 / 38.72 s | 167–170 s | 1.50–1.64 GB | 16.2–18.0 s |
| **ATM10 8.7** (its own user_jvm_args) | quiet sandbox | 3 | **88.14 / 86.22 / 88.19 s** | 290–293 s | 8.0–8.6 GB | **151–166 s** |
| RLCraft 2.9.3 (Forge 1.12.2 14.23.5.2859, Java 8, -Xmx8G; the pack ships no JVM args) | build host (load 2.6–5.7), `/forge gen 520 64 520 1024 0` timed to its "Finished generating" line; 737 / 783 / 786 new chunks of the 1,024 positions | 3 | 28.05 / 29.89 / 30.48 s | 53.5–55.8 s | 4.04–4.07 GB | 64.1–70.8 s |
| vanilla 1.21.1 control, same job | build host, forceload | 1 | 44.57 s | 179.5 s | 1.45 GB | 17.1 s |
| ATM10 8.7 + `-XX:InitiatingHeapOccupancyPercent=45 -XX:G1MixedGCLiveThresholdPercent=85` | quiet sandbox | 3 | 86.99 / 90.24 / 91.41 s | 285–303 s | 8.1–8.7 GB | 156–161 s |
| vanilla 26.4 (-Xmx4G) | Calcite's own script, interleaved, build host | 3 | 18.4 / 19.3 / 19.7 s | 96–101 s | 1.05–1.13 GB (VmHWM) | — |
| Calcite 26.4 beta 4 | Calcite's own script, interleaved | 3 | 5.6 / 5.7 / 6.2 s | 26–27 s | 0.30–0.31 GB (VmHWM) | — |
| vanilla 26.4 (-Xmx4G) | chunks.ts, interleaved | 2 | 18.8 / 21.5 s | 98–105 s | 1.15–1.19 GB | 10.8–10.9 s |
| Calcite 26.4 beta 4 | chunks.ts, interleaved | 2 | 5.6 / 6.1 s | 27 s | 0.29–0.30 GB | 1.1 s |
| vanilla 1.21.1 (-Xmx4G) | chunks.ts | 2 (1 profiled) | 40.4 / 41.8 s | 166–172 s | 1.62–1.84 GB | 16.3–16.4 s |
| **ATM10 8.7** (NeoForge 21.1.268, 468 mods, its own user_jvm_args: G1, -Xms4G -Xmx8G, AlwaysPreTouch) | chunks.ts | 3 (1 profiled) | **91.7 / 105.7 / 114.1 s** | 283–333 s | 8.2–8.5 GB | **143–167 s** |

The quiet-sandbox rows are the reference: one compute job on a GCP e2-standard-8 (AMD EPYC 7B12, 8 vCPU, load 1–3 before each run), servers interleaved round by round, spread under 4% for every server ([results/chunks-2026-12-13.jsonl](results/chunks-2026-12-13.jsonl) and [results/chunks-2026-12-14.jsonl](results/chunks-2026-12-14.jsonl), rows from 23:40 UTC on 2026-12-13 onward). The build host rows below them shared the machine with live ARK servers and the ARK project's builds, which is why ATM10 there ranged 92–114 s.

Reading: Calcite's claim holds on this box (3.4× faster, 3.8× less CPU, 3.6× less memory). Vanilla already spreads generation over ~5 cores (100 CPU-s in 19 s); Calcite also uses ~4.6 cores, so its win is CPU per chunk, not more threads. Vanilla 1.21.1, the version ATM10 runs, is 2× slower than 26.4 on the same test. ATM10 is 2.3× slower than vanilla 1.21.1 and 16× slower than Calcite, keeps only ~3 cores busy (vanilla ~4), and its first `execute if loaded` answers came ~80 s into the run: the main thread was blocked first.

ATM10 generation profile (async-profiler itimer, every thread, [results/chunks-2026-12-13.jsonl](results/chunks-2026-12-13.jsonl) row with `profile`). itimer under-samples on this many threads (134 sampled CPU-s against 303 measured by the cgroup), so read shares, not seconds:

| stage (deepest matching frame) | share of sampled CPU |
| --- | --- |
| GC + JIT (C2 compiler 9.8%, G1 concurrent marking 9%) | 30.9% |
| noise: density functions + aquifers (vanilla code) | 28.8% |
| features: decoration (ores, trees, mod features) | 13.7% |
| other | 7.8% |
| surface rules | 6.8% |
| chunk system, tickets, scheduling | 4.9% |
| structure starts + references | 2.5% |
| lighting 1.6%, carvers 1.1%, biomes 1.0%, saving 0.5%, structure pieces 0.4% | 4.6% |

### Noise fill scorecard (Stage 4.2a, `bun tools/density/run.ts`)

Vanilla 1.21.1's stock noise fill (`NoiseBasedChunkGenerator` doFill, no structures) for the same 1,024 chunks, seed 12345, one pinned core, 3 warm-ups then 5 timed repeats per JVM. Quiet GCP e2-standard-8 (AMD EPYC 7B12, load ~1.2), two JVMs in one compute job, 2026-12-14:

| JVM | median ms/chunk | spread | checksum |
| --- | --- | --- | --- |
| 1 | 29.7 | 29.2–29.9 | e5e6e21218315f16/eb5ebca22104d9d7/1332bc6c030f7743 |
| 2 | 32.5 | 32.3–32.8 | same |

### The compiled fill in the real fill (Stage 4.2c, quiet GCP e2-standard-8, AMD EPYC 7B12, load 1.1-1.3, 2026-12-14)

`compute --need quiet,cpu:16g -- tools/job.sh density-fill`: the same 1,024 chunks, one pinned core, 3 warm-ups then 5 timed repeats, each side in its own JVM (`--fill stock` / `--fill compiled`, so neither JIT sees the other side's types), interleaved stock, compiled, stock, compiled. Rows: [results/density-2026-12-14.jsonl](results/density-2026-12-14.jsonl) (job `density-fill-20261214-062958-b8db05d1061d-6df72df4`, commit 8a9ea90), log: [results/density-fill-2026-12-14.log](results/density-fill-2026-12-14.log).

| JVM | fill | median ms/chunk | spread | block checksum |
| --- | --- | --- | --- | --- |
| 1 | stock | 25.37 | 25.22-25.67 | e5e6e21218315f16 |
| 2 | compiled | 22.13 | 22.02-22.41 | e5e6e21218315f16, every repeat |
| 3 | stock | 25.44 | 25.28-25.73 | e5e6e21218315f16 |
| 4 | compiled | 21.05 | 21.03-21.36 | e5e6e21218315f16, every repeat |

Reading: the compiled fill is 13-17% less CPU per chunk than stock's fill with identical blocks (1.15-1.21x; every cell took the fast path, `cells_slow=0`, compile 2.5-2.7 s once per JVM). That is the fill only, about a quarter of ATM10's generation CPU, so on its own it is ~4% of a chunk; the compiled fill's own profile puts the aquifer at 38% of what is left, which is why the compiled aquifer is next. The two compiled rows were written without their timing (density/run.ts did not parse `fill_median`); they were filled in from the job's log, and run.ts now parses it and refuses a timed row without a number (tools/lib/density-summary.test.ts).

### Calcite's terrain engine vs Java vs the compiled router (quiet GCP e2-standard-8, Intel Xeon 2.20 GHz, load 1.0, 2026-12-14)

Same 1,024 chunks, one pinned core, Calcite fork `mods/terrain-1.21` e51dff6 built with its shipping `dist` profile (opt-level 3, thin LTO; no PGO), interleaved round by round. Log: [results/density-calcite-vs-java-2026-12-14.log](results/density-calcite-vs-java-2026-12-14.log).

| engine | blocks vs Java | round 1 | round 2 | round 3 |
| --- | --- | --- | --- | --- |
| Java stock fill | reference | 56.3 ms/chunk | 53.6 | (cut off) |
| Calcite, its own f32 path | 15 of 100.7M differ | 55.6 | 55.4 | 55.3 |
| Calcite, exact f64 mode | identical | 144.7 | 144.9 | (cut off) |
| Compiled router, finalDensity points only | identical | 2.40x faster than stock points | 2.52x | (cut off) |

Reading: on ATM10's terrain, Calcite's engine is no faster than Java (f32) and 2.6x slower when it has to match Java exactly, so a Calcite-engine fork buys no speed here. The compiled Java router is 2.4-2.5x faster on the same math with identical results; it covers point evaluation only, so the fill-level gain is the next measurement (wiring it into NoiseChunk's cell interpolation).

The spread inside a JVM is under 2%, but the two JVMs differ by 9% (JIT decisions differ per run), so a faster evaluator has to beat stock across several JVMs, not one. The checksum matches the build host runs bit for bit, so it holds across machines. At ~30 ms/chunk, the 1,024 chunks are ~31 core-seconds of noise fill, against 167 CPU-s for vanilla 1.21.1's whole chunk test.

By owner (self time) `net.minecraft.world` is 43% and no mod package reaches 1.5%: ATM10's terrain cost is the vanilla generator plus GC and JIT, made heavier by more biomes, features and structures, not one slow mod. The main thread (11.5% of samples) spent its time blocked inside `/forceload` (`ForceLoadCommand` → `ServerLevel.setChunkForced` → `ServerChunkCache.getChunk`, 35%; the same synchronous path on every server) running chunk-completion tasks while it waited, 29% of it `FlowingFluid.tick`; and in mods' server-started handlers that run after "Done": ComputerCraft rebuilding creative tabs (`CommonHooks.onServerStarted` → `CreativeModeTabs.tryRebuildTabContents`, 2.6 s sampled) and MEGA Cells scanning every recipe (`CompressionService.loadRecipes`, ~2.4 s sampled), so "Done" is not ready on ATM10. A first chunks.ts version asked over RCON one chunk at a time and measured Calcite at 55.7 s: Calcite answers one RCON command per tick, so the test measured RCON.

### ATM10 start-up (2.5 minutes)

`chunks.ts --profile-start` (async-profiler as a JVM agent from the first instruction to "Done", itimer, every thread; shares, since itimer under-samples). Two runs, 151 s and 183 s wall (box shared with two workers):

| stage (deepest matching frame) | share of sampled CPU |
| --- | --- |
| GC + JIT compiling | 45% / 45% |
| datapacks: recipes, tags, loot, advancements | 13% / 15% |
| registries | 12% / 13% |
| mod construction + events | 10% |
| world creation + spawn chunks | 6% |
| mod discovery + jar scanning | 6% |
| class loading + bytecode transform (Mixin, loader) | 5% |
| KubeJS scripts | 0.3% |

Reading: the Java runtime warming up and collecting is half of start-up; the game's own data loading is a quarter; Mixin rewriting and KubeJS are small. The next profiles split JIT from GC (`b56df85`). After "Done", mods' server-started handlers keep the main thread busy for seconds more (see the generation profile above).

## Assumptions (law, requirement or choice)

| assumption | kind | note |
| --- | --- | --- |
| exact gameplay parity with the stock server, including mods | requirement | Jon: "100% vanilla & mod exact parity" |
| works on any version and loader without per-version names | requirement | Jon: "any minecraft version and mod" |
| the main thread is the bottleneck, so MSPT is the number | half true (measured) | the main thread is the bottleneck (99% of a core at Super-Heavy), but vanilla MSPT leaves out between-tick packet work, 2/3 of the main thread there; judge on wall ms/tick and main CPU ms/tick |
| a JNI call per entity is cheap enough | choice, likely false | JNI crossings cost ~10–50 ns each; native only pays when work is batched per tick, not per entity |
| `java.util.zip` is "slow Java zlib" | false | `Deflater` already calls native zlib; the win is libdeflate's faster whole-buffer path and fewer copies, ~2–3×, not 10× |
| io_uring lowers MSPT | choice, unproven | Netty runs on its own threads; it can lower CPU and latency, MSPT only if the tick waits on it |

## Experiments

| date | hypothesis | predicted | measured | parity | kept? | commit |
| --- | --- | --- | --- | --- | --- | --- |
| 2026-12-13 | ATM10 (NeoForge 21.1.268) runs on Java 25 and starts or generates faster there | runs; small start-up gain | one interleaved pair: Java 21 start 162.1 s, 89.3 s, 281 CPU-s, 8.1 GB; Java 25 start 138.4 s, 98.1 s, 290 CPU-s, 8.4 GB (a worker's bots briefly attached near the end of the Java 25 window); the AOT-cache training run (`-XX:AOTCacheOutput`) start 138.6 s, 91.5 s, but wrote no cache: it is dumped at JVM exit and the harness stops the scope 90 s into shutdown, and 2,837 classes were skipped (signed jars, early-linked, loader-transformed) | no gameplay change | Java 25 works, speed inside the noise; AOT cache parked (ceiling is JDK and plain libraries) | 7c1a0f0 |
| 2026-12-14 | Compact object headers (JEP 519, `-XX:+UseCompactObjectHeaders` on Java 25) shrink ATM10's live heap with no mod change; and how much of ATM10's 8.3 GB is live | Oracle's figure: ~22% less heap, ~8% less CPU | quiet GCP Xeon 2.2 GHz, chunk test, 2 interleaved rounds each, GC logs: live heap after GC in the second half of the run, Java 21 2.67 GB min / 3.15-3.35 GB median, Java 25 2.66 / 3.19-3.32, Java 25 + compact headers **2.46 / 2.96** (-8%); class metadata (metaspace) 733-747 MB in all; CPU 432-437 s, start 182-199 s, all inside the noise; RSS 8.0-8.6 GB in every variant because the pack pre-touches its 8 GB heap | no gameplay change | yes as a recommendation: -8% live heap for one flag. The bigger RAM lever is sizing: ATM10 needs ~3-3.5 GB heap + ~0.75 GB class metadata, under half the 8.3 GB it reserves | (this commit) |
| 2026-12-13 | Starting G1 concurrent marking later (`InitiatingHeapOccupancyPercent` 45 instead of ATM10's 15, `G1MixedGCLiveThresholdPercent=85`) cuts the 9% G1 marking share and speeds ATM10 generation | 5–10% faster; the noisy build host pairs suggested 25% | quiet sandbox, interleaved with stock ATM10, 3 rounds: 87.0 / 90.2 / 91.4 s vs 88.1 / 86.2 / 88.2 s, 285–303 vs 290–293 CPU-s, same peak memory, start 156–161 vs 151–166 s | no gameplay change | no: inside the noise, slightly worse. DEAD-END; the build host "win" was ARK load landing on the stock runs | (this commit) |
| 2026-12-13 | Generational ZGC beats ATM10's tuned G1 flags on generation (GC + JIT was 31% of sampled generation CPU) | fewer GC CPU-seconds, faster 1,024 chunks | ATM10 chunk test, same session: G1 114.1 s, 333 CPU-s, 8.2 GB peak, start 167 s; ZGC (`-XX:-UseG1GC -XX:+UseZGC -XX:+ZGenerational`, same -Xms4G -Xmx8G) 113.5 s, 302 CPU-s, **12.0 GB** peak, start **201 s**. A first ZGC run under the 14 GB cgroup cap died silently while creating the world. ([results/chunks-2026-12-13.jsonl](results/chunks-2026-12-13.jsonl)) | no gameplay change | no: same speed, +47% memory, slower start. DEAD-END for the GC swap; the JVM lever left is JIT warm-up (AOT cache) and allocating less | bfa0d7d |
| 2026-12-10 | libdeflate level 6 beats `Deflater(6)` on chunk data, including the JNI call (Track 2, `native/mchyper`) | 2–3× | 2.1× on 1,202 real region chunks (13.7 MB: 217 → 104 ms), 2.3× on one 153 KB chunk, output 1.4% smaller; 4 KB 1.6×, 1 KB even, 256 B 12% slower ([results/20261210-060535-native-kernels-bench.jsonl](results/20261210-060535-native-kernels-bench.jsonl)) | decompressed bytes identical through the JDK's `Inflater` for all 1,202 chunks × levels 1/6/9/12 × raw/zlib/gzip, Java 8/17/21/25 (`cargo test -p mchyper`); server oracle pending | yes, for buffers ≥ 2 KB | 7525393 |
| 2026-12-10 | libdeflate inflate beats `Inflater` (Track 2) | 2–3× | 3.1× (30.1 → 9.8 ms on the same 1,202 chunks) | identical bytes, including Minecraft's own stored zlib/gzip chunks | yes | 7525393 |
| 2026-12-10 | AVX2 tracking-range sweep (`trackXZ`) beats Java's per-pair math (Track 2) | floor ~0.2 ns/pair (about 11 µops per 4 pairs at ~4/cycle) | kernel 0.27 ns/pair at 100 × 5,000 (137 µs; 7.6× scalar Rust); with copy + JNI + reading bits 154 µs against 1.06 ms of Java math (6.9×); break-even ~100–200 pairs (1 × 64 still loses: 177 vs 146 ns) | bit-identical to Java, real 26.1.2 `Vec3.subtract` on Java 25, NaN/±0/∞/huge coords/negative ranges, AVX2 and scalar paths, Java 8/17/21/25 | yes | 7525393 |
| 2026-12-10 | `trackXZ` with a seen mask as a conservative prefilter for `ChunkMap.move` (Track 2; stock stage is 318 ms/tick, ~760 ns/pair, per Track 3's 1.21.1 profile) | stage cost ∝ pairs that can change state | 80 moving players × 5,200 entities: 15% of pairs marked near spawn (400-block square), 0.2% spread over 4,000 blocks; native call + walking marks 0.26–0.76 ms/tick plus an entity snapshot ~0.1 ms/tick (box under load, noisy). If marked pairs cost the stock average, the stage drops from ~318 ms to ~48 ms near spawn. Projection only, not measured in a server | exact by construction (stock `updatePlayer` runs for every marked pair; unmarked pairs are stock no-ops); needs the Track 1 hook and the oracle | pending Track 1 | 7525393 |
| 2026-12-10 | AVX2 box query on a 2-block XZ hash grid (`aabbQuery`) beats a 16³-section walk in Java (Track 2) | 10–30 µs at 5,000 boxes | 5,000 boxes × 5,000 queries 6.7 → 1.6 ms (4.2×), 20,000: 7.6×, 512: 1.4×, 48–128: 2.2–2.3× slower, so break-even ~400 boxes. About 290 ns/query against ~39 candidates scanned: the cost is cell lookups and cache misses, not compares. Stock profile puts entity push at 0.1% and `getEntities` at 3.7%, and a per-tick batch is not parity-safe mid-tick (docs/bridge.md, snapshot rule), so parked | identical index lists to Java brute force, real 26.1.2 `AABB.intersects`, with and without the section filter, AVX2 and scalar paths | in the library, not for hooking yet | 7525393 |
| 2026-12-10 | Parity oracle catches a small collision bug while stock passes (Track 3, `tools/oracle.ts`) | stock-vs-stock identical after masking measured noise; a 1e-7 → 0.03 collision-epsilon change detected | superflat course, randomness frozen by gamerules, 417 entities summoned in one tick, full entity NBT at ticks 1/5/20/60/120/200 + every block. stock-1 vs stock-2: 8/318 entities differ (all items: their ground movement is gated on `(tickCount + entityId) % 4` and the id counter is not fixed between runs), 0/8,162 blocks; with those 8 masked, held-out stock-3 matches stock-1 and stock-2 bit for bit; the injected bug (`tools/inject`, ASM agent changing the epsilon in every `(…D)D` method that loads 1.0E-7) changes 64/310 entities, max Δpos 9.2 blocks ([results/oracle-proof-vanilla-1.21.1-2026-12-10-eps0.03.jsonl](results/oracle-proof-vanilla-1.21.1-2026-12-10-eps0.03.jsonl), mask [results/oracle-mask-vanilla-1.21.1.json](results/oracle-mask-vanilla-1.21.1.json)) | — | yes: `bun tools/oracle.ts compare stock.json patched.json` is the parity gate | Track 3 |
| 2026-12-10 | Track 1 entity-tracking patch (agent, `track` on by default): `ChunkMap.move` runs stock `updatePlayer` only for pairs `trackXZ` marks (player-only bound B, entity bound ∞, so a superset) or whose player already sees the entity; the update is proved a no-op for the rest from its bytecode | stage 318 → ~48 ms/tick (Track 2's projection) | vanilla 1.21.1 heavy, interleaved A/B 2+2 on a busy box (other CPU 170–650%): TPS 1.81 / 1.10 → 2.02 / 1.92, main CPU ms/tick 550 / 772 → 490 / 510, chunks/s 16.3 / 5.6 → 26.9 / 32.7, main RTT p99 8.4 / 10.6 s → 6.7 / 6.6 s. Patched profile: tracking stage **318 → 100 ms/tick** (40% stock pairs, 28% per-sweep position snapshot, 22% watcher-set lookups); the freed main-thread time goes to chunk sending, now the top stage at 137 ms/tick, so TPS moves little while chunk throughput doubles. 708M pairs over 2 runs, 73% skipped ([results/20261210-073327…hyper-track.jsonl](results/20261210-073327-vanilla-1.21.1-heavy-hyper-track.jsonl), [074519](results/20261210-074519-vanilla-1.21.1-heavy-hyper-track.jsonl), stock [071912](results/20261210-071912-vanilla-1.21.1-heavy-stock.jsonl), [075542](results/20261210-075542-vanilla-1.21.1-heavy-stock.jsonl), profile [081232](results/20261210-081232-vanilla-1.21.1-heavy-custom-prof.jsonl)) | shadow: 0 mismatches in 3,828 sweeps re-run fully stock (every skipped pair re-run, none added); oracle SAME (0/310 entities, 0/8,162 blocks; the course has no players, so it proves the agent leaves world state alone, not tracking); unit test: patched fixture world matches stock add/remove exactly, `fault=track` caught on the first sweep | yes | see git log `agent: entity-tracking patch` |
| 2026-12-10 | Track 4 tracking pass 2 (write barrier keeps entity positions, watcher sets as per-player bitsets, predicted slots; tag `p2v7`) on both targets; recorded 2026-12-14 from the run files Track 4 left uncommitted when the Opus rate limit stopped it | tracking stage near its floor; Forge's tracking site skipped when its loop touches < 1/8 of entries | Super-Heavy interleaved A/B, `bun agent/absum.ts --scenario heavy --since 20261210-0940 --until 20261210-1150`. **Forge 1.20.1 + 31 mods** (stock ×4, p2 ×3): TPS 1.24 (1.01–1.42) → 1.44 (1.42–1.47), main CPU ms/tick 792 → 672, chunks/s 18.1 → 44.4 (2.5×), main RTT p99 8.3 → 5.5 s. **Vanilla 1.21.1** (×4 / ×3): TPS 2.26 → 2.25, main CPU 448 → 448, chunks/s 17.6 → 64.4 (3.7×). Track 4's own caveat: in Super-Heavy the bots move on wall time, so a faster server is asked for more chunks and TPS hides the gain; a fixed-work scenario is needed for a TPS claim. Box other CPU 37–215% | not recorded for these runs (their agent manifests were in a scratch folder that is gone); pass 2's evidence is its profiled run (0 mismatches in 17.6M shadow-checked pairs), the offline check on all 21 server versions 1.19.2–26.2 plus Forge 1.20.1, and the Forge oracle PROVEN | yes (on by default) | 9f88bb7 and the `agent: pass 2` commits before it |

## Parity oracle

`bun tools/oracle.ts prove --target <t>` (≈6 min on vanilla) learns the stock noise mask and proves the oracle; `bun tools/oracle.ts run --target <t> --agent <jar> --name hyper` then `bun tools/oracle.ts compare <stock>/snap.json <hyper>/snap.json` is the gate for any patch (exit 1 on any difference outside the committed mask). It covers sliding and wall contact at 4 speeds on two floors, a 1-wide gap that a 0.6-wide mob fits and a 0.9-wide mob does not, drops onto 20 partial block shapes, a crowd of 16 mobs pushing each other, water flow, minecarts, boats, falling blocks and arrows. It does not cover mob AI (random by design); the bench's run-level counts do that coarsely.

Since commit 33e5b81 the course builds its own sealed stone box (air inside, solid floor) and compares only blocks inside it, and the game drives the run in ticks (build when every corner is loaded, `say` markers the tool waits on). Reason: Forge 1.20.1 + mods ignores `level-type=flat`, so the first Forge proof put the course in deepslate caves next to lava lakes that leaked in on run-dependent timing and failed held-out stock ([NOT PROVEN, kept](results/oracle-proof-forge-1.20.1-2026-12-10-eps0.03.jsonl) in git history at 61d9bd8). Snapshots from before and after that commit are not comparable: compare a patched run only with stock runs of the same course.

**Vanilla 1.21.1 on the sealed course: PROVEN** again ([proof](results/oracle-proof-vanilla-1.21.1-2026-12-10-eps0.03.jsonl), [mask](results/oracle-mask-vanilla-1.21.1.json)): 310 entities × 6 snapshots + 5,581 blocks identical across three stock runs; the injected bug changes 64 entities.

**Forge 1.20.1 + 31 mod jars: PROVEN** ([proof](results/oracle-proof-forge-1.20.1-2026-12-10-eps0.03.jsonl), [mask](results/oracle-mask-forge-1.20.1.json)): 247 entities × 6 snapshots + 5,581 blocks identical across three stock runs; the injected eps 0.03 bug changes 51 of them (minecarts 11, creepers 11, armor stands 10, boats 8, slimes 8, iron golems 3; max Δpos 9.2). Gap: all 71 dropped items differ stock-vs-stock on Forge (8 on vanilla) and are masked, so item physics is not covered on Forge yet.

## Networking (Track 3, io_uring)

Two tools, both A/B against stock epoll on this box:

- `bun tools/netbench.ts --label L -- --players N --packets P --size B` runs the same Minecraft-shaped traffic (N sockets, P frames of B bytes per player per tick at 20 Hz, one 40-byte move back per player per tick) through three server loops in `native/mchyper-net`: epoll with one `write` per packet (Netty's worst case), epoll with one `write` per player per tick (Netty's flush batching), and raw `io_uring` (one registered buffer per player, one `WriteFixed` per player, one `submit` per tick, multishot `RecvMulti` into a provided-buffer group). It reports server CPU µs per tick, ns per packet, syscalls per tick and send→receive latency, interleaved over repeats.
- `bun tools/bench.ts ab --b-name uring --b-agent @netswap` runs the real server with Netty's own socket on Netty's io_uring transport (`tools/netswap`, test-only: swaps `EpollServerSocketChannel`/`EpollEventLoopGroup` for the incubator's `IOUring*` classes built on the same Netty 4.1.97; nothing else changes). bench records Netty-thread CPU split into user and kernel time, so the kernel share bounds what any transport change can save.

Found so far:

- **Buffer rings work on this kernel** (correction: an earlier line here said 6.8.0-151 rejects `IORING_REGISTER_PBUF_RING` with `EINVAL`; that came from an early version of the code and was not re-checked; the current mmap'd page-aligned ring registers at every size tried, 4–80 players, and both full-size runs below used it). The legacy `IORING_OP_PROVIDE_BUFFERS` fallback stays for kernels before 5.19; the backend name says which path ran (`uring` = buffer ring, `uring-legacy-pbuf`).
- **netbench, Minecraft-shaped loopback traffic, 3 interleaved repeats each** (server-side CPU per tick on one thread, every frame delivered in every run):

| shape | backend | CPU per tick | ns per packet | syscalls per tick | send→receive latency p50 / p99 |
| --- | --- | --- | --- | --- | --- |
| Super-Heavy: 80 players × 600 packets × 12 B | epoll, one `write` per packet | 240–246 ms | 5,008–5,121 | 48,160 | 120 / 250 ms (cannot keep up with 20 Hz) |
| | epoll, one `write` per player per tick | 0.88–2.40 ms | 18–50 | 225–232 | 0.7–2.0 / 1.6–5.4 ms |
| | raw io_uring, 1 submit per tick | 1.50–1.99 ms | 31–41 | 1 | 1.3–2.1 / 5.6–5.8 ms |
| Load: 20 players × 60 packets × 24 B | epoll per packet | 7.1–14.9 ms | 5,923–12,387 | 1,236–1,241 | 3.5–6.4 / 8.5–23 ms |
| | epoll batched | 0.21–0.56 ms | 177–471 | 56–61 | 0.19–0.43 / 0.38–1.1 ms |
| | io_uring | 0.20–0.49 ms | 164–412 | 1 | 0.19–0.51 / 0.71–1.2 ms |

  ([heavy shape](results/20261210-104208-netbench-vanilla-heavy-shape.jsonl), [load shape](results/20261210-104940-netbench-load-shape.jsonl)). Reading: **batching is the lever, 100–270× over a syscall per packet; io_uring on top of batching removes the remaining syscalls (≈230 → 1 per tick) but its CPU falls inside batched epoll's spread at both shapes.** The floor for the Super-Heavy shape is ~0.2 ms (576 KB of frames per tick at memory speed plus 80 kernel TCP sends of ~1–2 µs); io_uring is ~8× above it, and most of that is building 48,000 frames, not I/O.
- **Where real servers sit** (`bench --strace`, exact socket syscalls for a whole run): Forge 1.20.1 + mods at Load makes **1.10 `sendto` per packet sent** (1,135,022 for 1,200,908 packets; 43% of all traced syscall time), the per-packet row above. That is why its Netty threads spend 41% of a core in the kernel at Super-Heavy, against vanilla 1.21.1's 4.6%: vanilla's Netty already batches its flushes ([Forge Load strace](results/20261210-101446-forge-1.20.1-load-stock.jsonl)).
- **Vanilla 1.21.1 cannot load Netty's io_uring transport by itself.** The bundler loads Netty in its own `URLClassLoader`, and Netty's `NativeLibraryLoader` binds the `.so` to whichever loader resolves `NativeLibraryUtil`, so JNI could not see the transport classes until the test loader defined its own copy.
- **Netty's incubator io_uring transport breaks Forge 1.20.1** (parity fail, so no speed number): with the swap in (build 0.0.15, made on Netty 4.1.81; Forge ships 4.1.82), 0/20 bots joined: every client got a zlib "incorrect header check", and the server logged FML "unexpected index 0 in client reply" for bytes the same bot sends correctly over epoll. The transport garbles the stream in both directions on this server. An echo test on Forge's own Netty jars passed, so only real traffic catches it. Stock side of that A/B: [results/20261210-105349-forge-1.20.1-load-stock.jsonl](results/20261210-105349-forge-1.20.1-load-stock.jsonl). Forge's per-packet `sendto` is still the biggest networking gap measured; the fix that fits it is batching flushes (one write per player per tick), which epoll already does well per netbench, not this transport.
