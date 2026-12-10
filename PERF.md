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
