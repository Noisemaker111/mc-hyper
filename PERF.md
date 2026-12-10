# MC Hyper performance ledger

The number Jon feels: **server tick time (MSPT p95/p99) under real load**, with TPS held at 20 and zero parity differences. Secondary: RAM, GC pause ms, CPU-seconds per tick, chunk-send latency to a moving player, bytes on the wire.

`bun tools/bench.ts` writes one JSONL line per stage per run under `results/`; `bun tools/bench.ts report` prints the latest run and its diff against the previous one.

## Hardware (dev-box, measured 2026-12-10)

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
| vanilla 1.21.1 | Load (20 bots) | running | | | | | | | | | |
| Forge 1.20.1 + 31 mod jars | Load (20 bots) | running | | | | | | | | | |
| vanilla 1.21.1 | Idle | running | | | | | | | | | |
| Forge 1.20.1 + 31 mod jars | Idle | running | | | | | | | | | |

Forge Super-Heavy profile (main thread, ms/tick): entity ticking 414 (movement + collision 116, goal selectors 82, `getEntities` 53, brains 39, pathfinding 33), between-tick tracking 228, chunk tick 16, chunk sending 15. Code in the mods' own packages is only ~4% of samples (Mixin-merged code counts as the game's), and itable/vtable stubs are 17%: the same hot loops as vanilla, made ~3× heavier by more entity types and deeper call chains, not a few slow mods.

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
| 2026-12-10 | libdeflate level 6 beats `Deflater(6)` on chunk data, including the JNI call (Track 2, `native/mchyper`) | 2–3× | 2.1× on 1,202 real region chunks (13.7 MB: 217 → 104 ms), 2.3× on one 153 KB chunk, output 1.4% smaller; 4 KB 1.6×, 1 KB even, 256 B 12% slower ([results/20261210-060535-native-kernels-bench.jsonl](results/20261210-060535-native-kernels-bench.jsonl)) | decompressed bytes identical through the JDK's `Inflater` for all 1,202 chunks × levels 1/6/9/12 × raw/zlib/gzip, Java 8/17/21/25 (`cargo test -p mchyper`); server oracle pending | yes, for buffers ≥ 2 KB | 7525393 |
| 2026-12-10 | libdeflate inflate beats `Inflater` (Track 2) | 2–3× | 3.1× (30.1 → 9.8 ms on the same 1,202 chunks) | identical bytes, including Minecraft's own stored zlib/gzip chunks | yes | 7525393 |
| 2026-12-10 | AVX2 tracking-range sweep (`trackXZ`) beats Java's per-pair math (Track 2) | floor ~0.2 ns/pair (about 11 µops per 4 pairs at ~4/cycle) | kernel 0.27 ns/pair at 100 × 5,000 (137 µs; 7.6× scalar Rust); with copy + JNI + reading bits 154 µs against 1.06 ms of Java math (6.9×); break-even ~100–200 pairs (1 × 64 still loses: 177 vs 146 ns) | bit-identical to Java, real 26.1.2 `Vec3.subtract` on Java 25, NaN/±0/∞/huge coords/negative ranges, AVX2 and scalar paths, Java 8/17/21/25 | yes | 7525393 |
| 2026-12-10 | `trackXZ` with a seen mask as a conservative prefilter for `ChunkMap.move` (Track 2; stock stage is 318 ms/tick, ~760 ns/pair, per Track 3's 1.21.1 profile) | stage cost ∝ pairs that can change state | 80 moving players × 5,200 entities: 15% of pairs marked near spawn (400-block square), 0.2% spread over 4,000 blocks; native call + walking marks 0.26–0.76 ms/tick plus an entity snapshot ~0.1 ms/tick (box under load, noisy). If marked pairs cost the stock average, the stage drops from ~318 ms to ~48 ms near spawn. Projection only, not measured in a server | exact by construction (stock `updatePlayer` runs for every marked pair; unmarked pairs are stock no-ops); needs the Track 1 hook and the oracle | pending Track 1 | 7525393 |
| 2026-12-10 | AVX2 box query on a 2-block XZ hash grid (`aabbQuery`) beats a 16³-section walk in Java (Track 2) | 10–30 µs at 5,000 boxes | 5,000 boxes × 5,000 queries 6.7 → 1.6 ms (4.2×), 20,000: 7.6×, 512: 1.4×, 48–128: 2.2–2.3× slower, so break-even ~400 boxes. About 290 ns/query against ~39 candidates scanned: the cost is cell lookups and cache misses, not compares. Stock profile puts entity push at 0.1% and `getEntities` at 3.7%, and a per-tick batch is not parity-safe mid-tick (docs/bridge.md, snapshot rule), so parked | identical index lists to Java brute force, real 26.1.2 `AABB.intersects`, with and without the section filter, AVX2 and scalar paths | in the library, not for hooking yet | 7525393 |
| 2026-12-10 | Parity oracle catches a small collision bug while stock passes (Track 3, `tools/oracle.ts`) | stock-vs-stock identical after masking measured noise; a 1e-7 → 0.03 collision-epsilon change detected | superflat course, randomness frozen by gamerules, 417 entities summoned in one tick, full entity NBT at ticks 1/5/20/60/120/200 + every block. stock-1 vs stock-2: 8/318 entities differ (all items: their ground movement is gated on `(tickCount + entityId) % 4` and the id counter is not fixed between runs), 0/8,162 blocks; with those 8 masked, held-out stock-3 matches stock-1 and stock-2 bit for bit; the injected bug (`tools/inject`, ASM agent changing the epsilon in every `(…D)D` method that loads 1.0E-7) changes 64/310 entities, max Δpos 9.2 blocks ([results/oracle-proof-vanilla-1.21.1-2026-12-10-eps0.03.jsonl](results/oracle-proof-vanilla-1.21.1-2026-12-10-eps0.03.jsonl), mask [results/oracle-mask-vanilla-1.21.1.json](results/oracle-mask-vanilla-1.21.1.json)) | — | yes: `bun tools/oracle.ts compare stock.json patched.json` is the parity gate | Track 3 |

## Parity oracle

`bun tools/oracle.ts prove --target <t>` (≈6 min on vanilla) learns the stock noise mask and proves the oracle; `bun tools/oracle.ts run --target <t> --agent <jar> --name hyper` then `bun tools/oracle.ts compare <stock>/snap.json <hyper>/snap.json` is the gate for any patch (exit 1 on any difference outside the committed mask). It covers sliding and wall contact at 4 speeds on two floors, a 1-wide gap that a 0.6-wide mob fits and a 0.9-wide mob does not, drops onto 20 partial block shapes, a crowd of 16 mobs pushing each other, water flow, minecarts, boats, falling blocks and arrows. It does not cover mob AI (random by design); the bench's run-level counts do that coarsely.

## Networking (Track 3, io_uring)

Two tools, both A/B against stock epoll on this box:

- `bun tools/netbench.ts --label L -- --players N --packets P --size B` runs the same Minecraft-shaped traffic (N sockets, P frames of B bytes per player per tick at 20 Hz, one 40-byte move back per player per tick) through three server loops in `native/mchyper-net`: epoll with one `write` per packet (Netty's worst case), epoll with one `write` per player per tick (Netty's flush batching), and raw `io_uring` (one registered buffer per player, one `WriteFixed` per player, one `submit` per tick, multishot `RecvMulti` into a provided-buffer group). It reports server CPU µs per tick, ns per packet, syscalls per tick and send→receive latency, interleaved over repeats.
- `bun tools/bench.ts ab --b-name uring --b-agent @netswap` runs the real server with Netty's own socket on Netty's io_uring transport (`tools/netswap`, test-only: swaps `EpollServerSocketChannel`/`EpollEventLoopGroup` for the incubator's `IOUring*` classes built on the same Netty 4.1.97; nothing else changes). bench records Netty-thread CPU split into user and kernel time, so the kernel share bounds what any transport change can save.

Found so far:

- **Buffer rings are unavailable on this kernel.** `IORING_REGISTER_PBUF_RING` returns `EINVAL` on 6.8.0-151 even through the raw syscall with a page-aligned ring, so `mchyper-net` falls back to legacy `IORING_OP_PROVIDE_BUFFERS` (same multishot receive, one extra SQE per re-provided buffer, batched into the next submit). The backend reports which path it took (`uring` vs `uring-legacy-pbuf`).
- **Syscalls per tick, first small run** (4 players × 10 packets): epoll per packet 48, epoll batched 10.4, io_uring 1.0. CPU per tick 301 / 73 / 62.5 µs. Full-size runs at the Super-Heavy and Load shapes are queued.
- **Vanilla 1.21.1 cannot load Netty's io_uring transport by itself.** The bundler loads Netty in its own `URLClassLoader`, and Netty's `NativeLibraryLoader` binds the `.so` to whichever loader resolves `NativeLibraryUtil`, so JNI could not see the transport classes until the test loader defined its own copy. Forge 1.20.1 ships Netty 4.1.82 in a module layer; the A/B runs on vanilla first.
