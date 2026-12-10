# MC Hyper performance ledger

The number Jon feels: **server tick time (MSPT p95/p99) under real load**, with TPS held at 20 and zero parity differences. Secondary: RAM, GC pause ms, CPU-seconds per tick, chunk-send latency to a moving player, bytes on the wire.

`bun tools/bench.ts` writes one JSONL line per stage per run under `results/`; `bun tools/bench.ts report` prints the latest run and its diff against the previous one.

## Hardware (dev-box, measured 2026-12-10)

Xeon E3-1270 v6: 4 cores / 8 threads, 3.8–4.2 GHz, AVX2 + FMA (no AVX-512), 8 MB L3, DDR4 dual channel (~38 GB/s peak), 62 GiB RAM, Linux 6.8 with io_uring enabled (`io_uring_disabled=0`). Shared with live ARK servers, so every A/B is interleaved and reports the box's load next to it. Peak AVX2 FMA: 2 × 8 fp32 × 2 = 32 FLOP/cycle/core, about 134 GFLOP/s per core.

## Floor table

Floors are computed from the hardware numbers above for the Super-Heavy scenario (100 players, 5,000 entities, view distance 10). "Now" is filled by the stock baselines; nothing here is measured yet.

| stage (per tick unless noted) | work that cannot be skipped | floor | stock now | gap × |
| --- | --- | --- | --- | --- |
| whole tick | sum of the rows below | ~1 ms (est.) | — | — |
| entity movement + collision broadphase | 5,000 AABBs (6 doubles, 48 B each, 240 KB, fits L3) against a spatial grid, ~20 neighbours each = 100k box tests, 4 f64 lanes per AVX2 op (Minecraft uses double) | ~10–30 µs | — | — |
| entity tracking / relevancy | 100 players × 5,000 entities = 500k distance tests, 4 f64 lanes per op | ~20 µs | — | — |
| entity AI / pathfinding | mob logic; mostly branchy Java, cannot be vectorised safely | to measure | — | — |
| chunk send compression (Netty threads: lowers CPU and chunk latency, MSPT only if the tick waits on it) | 100 players × new chunks per tick when moving; libdeflate level 6 ~2–3× zlib throughput on whole buffers | bytes ÷ ~300 MB/s/core | — | — |
| network I/O | ~100 sockets × ~20–40 packets/tick; one batched `io_uring` submit per tick vs one syscall per flush | ~10–50 µs | — | — |
| lighting, fluids, random ticks | loaded chunks × sections; skip unchanged sections | to measure | — | — |
| region/NBT save | dirty chunks only, off the main thread | 0 on the tick | — | — |
| GC | allocation rate × pause model; off-heap hot state removes the churn | ~0 ms pauses (ZGC/Shenandoah or no churn) | — | — |

## Assumptions (law, requirement or choice)

| assumption | kind | note |
| --- | --- | --- |
| exact gameplay parity with the stock server, including mods | requirement | Jon: "100% vanilla & mod exact parity" |
| works on any version and loader without per-version names | requirement | Jon: "any minecraft version and mod" |
| the main thread is the bottleneck, so MSPT is the number | choice | verify with the profiler on each baseline before building kernels |
| a JNI call per entity is cheap enough | choice, likely false | JNI crossings cost ~10–50 ns each; native only pays when work is batched per tick, not per entity |
| `java.util.zip` is "slow Java zlib" | false | `Deflater` already calls native zlib; the win is libdeflate's faster whole-buffer path and fewer copies, ~2–3×, not 10× |
| io_uring lowers MSPT | choice, unproven | Netty runs on its own threads; it can lower CPU and latency, MSPT only if the tick waits on it |

## Experiments

| date | hypothesis | predicted | measured | parity | kept? | commit |
| --- | --- | --- | --- | --- | --- | --- |
| 2026-12-10 | libdeflate level 6 beats `Deflater(6)` on chunk data, including the JNI call (Track 2, `native/mchyper`) | 2–3× | 2.1× on 1,202 real region chunks (13.7 MB: 217 → 104 ms), 2.3× on one 153 KB chunk, output 1.4% smaller; 4 KB 1.6×, 1 KB even, 256 B 12% slower ([results/20261210-060535-native-kernels-bench.jsonl](results/20261210-060535-native-kernels-bench.jsonl)) | decompressed bytes identical through the JDK's `Inflater` for all 1,202 chunks × levels 1/6/9/12 × raw/zlib/gzip, Java 8/17/21/25 (`cargo test -p mchyper`); server oracle pending | yes, for buffers ≥ 2 KB | 7525393 |
| 2026-12-10 | libdeflate inflate beats `Inflater` (Track 2) | 2–3× | 3.1× (30.1 → 9.8 ms on the same 1,202 chunks) | identical bytes, including Minecraft's own stored zlib/gzip chunks | yes | 7525393 |
| 2026-12-10 | AVX2 tracking-range sweep (`trackXZ`) beats Java's per-pair math (Track 2) | floor ~0.2 ns/pair (about 11 µops per 4 pairs at ~4/cycle) | kernel 0.27 ns/pair at 100 × 5,000 (137 µs; 7.6× scalar Rust); with copy + JNI + reading bits 154 µs against 1.06 ms of Java math (6.9×); break-even ~100–200 pairs (1 × 64 still loses: 177 vs 146 ns) | bit-identical to Java, real 26.1.2 `Vec3.subtract` on Java 25, NaN/±0/∞/huge coords/negative ranges, AVX2 and scalar paths, Java 8/17/21/25 | yes | 7525393 |
| 2026-12-10 | `trackXZ` with a seen mask as a conservative prefilter for `ChunkMap.move` (Track 2; stock stage is 318 ms/tick, ~760 ns/pair, per Track 3's 1.21.1 profile) | stage cost ∝ pairs that can change state | 80 moving players × 5,200 entities: 15% of pairs marked near spawn (400-block square), 0.2% spread over 4,000 blocks; native call + walking marks 0.26–0.76 ms/tick plus an entity snapshot ~0.1 ms/tick (box under load, noisy). If marked pairs cost the stock average, the stage drops from ~318 ms to ~48 ms near spawn. Projection only, not measured in a server | exact by construction (stock `updatePlayer` runs for every marked pair; unmarked pairs are stock no-ops); needs the Track 1 hook and the oracle | pending Track 1 | 7525393 |
| 2026-12-10 | AVX2 box query on a 2-block XZ hash grid (`aabbQuery`) beats a 16³-section walk in Java (Track 2) | 10–30 µs at 5,000 boxes | 5,000 boxes × 5,000 queries 6.7 → 1.6 ms (4.2×), 20,000: 7.6×, 512: 1.4×, 48–128: 2.2–2.3× slower, so break-even ~400 boxes. About 290 ns/query against ~39 candidates scanned: the cost is cell lookups and cache misses, not compares. Stock profile puts entity push at 0.1% and `getEntities` at 3.7%, and a per-tick batch is not parity-safe mid-tick (docs/bridge.md, snapshot rule), so parked | identical index lists to Java brute force, real 26.1.2 `AABB.intersects`, with and without the section filter, AVX2 and scalar paths | in the library, not for hooking yet | 7525393 |
