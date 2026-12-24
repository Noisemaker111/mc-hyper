# MC Hyper Blood Spikes 1 & 3 — Exact Benchmark & Verification Results

Measured on the Linux build host: **Intel Xeon E3-1270 v6 @ 3.80 GHz** (4 physical cores / 8 threads, AVX2 + FMA, x86-64-v3), Ubuntu 24.04 (Linux 6.8.0-155).
Toolchains: **Blood `0.0.19 (#5e13f0cd, store vintage #c0ae8ad1)`** vs **`rustc 1.99.1`** (`-O -C target-cpu=x86-64-v3`, plus `-C overflow-checks=yes` for checked-arithmetic parity).

---

## 1. Build Times & Binary Sizes

| Metric | Blood (`spike1`) | Blood (`spike3` + `pkg/verify`) | Rust (`bench_spikes.rs`, `-O -C target-cpu=x86-64-v3`) |
|---|---:|---:|---:|
| **Cold release build** (`BLOOD_OBJ_CACHE=0`, fresh `.blood/`) | **3,420 ms** | — | 488 ms |
| **Warm 1-line incremental `blood check`** (code body edit) | **167 ms** | — | — |
| **Warm 1-line incremental `blood check`** (first warm edit) | **550 ms** | — | — |
| **Warm 1-line incremental `blood build`** (code body edit) | **1,464 ms** | — | — |
| **Release binary size (unstripped)** | **398,736 B (389 KiB)** | **460,800 B (~450 KiB)** | 4,648,640 B (4.43 MiB) |
| **Release binary size (`strip`ped)** | **398,728 B (389 KiB)** | — | 425,128 B (415 KiB) |

*Note: Blood's default release binary is already stripped and smaller than a stripped Rust binary (`389 KiB` vs `415 KiB`).*

---

## 2. Spike 1A — `@derive(std.SoA)` Entity Tick (`trackXZ` `f64x4` SIMD)

Workload: **100 players × 5,000 entities = 500,000 pairs**, Minecraft 1.18+ CIRCLE `trackXZ` (`dx*dx + dz*dz <= min(pr, er)^2`, separate mul+add matching Java/Rust bit-for-bit, seed `42`, bitset output + popcount).
Parity: **exact bit-for-bit match** across every word (`4,092` set bits in both Blood and Rust, plus NaN/Inf/`-0.0`/boundary unit tests).
Allocation gate: **`@budget(max_heap_allocs: 0)` passed (`heap_allocs = 0`)** and verified under **`BLOOD_RT_SCRUB=1`**.

| Variant | Best Time (500k pairs) | Best `ns/pair` | Mean `ns/pair` | vs Rust AVX2 (`-O`) | Notes |
|---|---:|---:|---:|---:|---|
| **Blood `f64x4` SIMD (hoisted 64-elem slice)** | **140.6 µs** (141.3 µs interleaved) | **0.281 ns/pair** (0.283) | **0.328 ns/pair** | **1.04×** (mean 0.98×) | 100% safe Blood, overflow checks ON, 0 heap allocs |
| **Blood `f64x4` SIMD (`BLOOD_RT_SCRUB=1`)** | **140.3 µs** | **0.281 ns/pair** | 0.396 ns/pair | **1.04×** | Zero scrub overhead on steady-state loop |
| Blood `f64x4` SIMD (initial draft, before hoisting) | 249.4 µs | 0.499 ns/pair | 0.579 ns/pair | 1.84× | 48 inner bounds checks exposed by `blood profile --asm` |
| **Rust `unsafe` AVX2 (`-O`, `track.rs` kernel)** | **135.5 µs** (134.5 µs solo) | **0.271 ns/pair** (0.269) | 0.335 ns/pair | 1.00× | Raw `_mm256_*` intrinsics, overflow checks OFF |
| **Rust `unsafe` AVX2 (`-O -C overflow-checks=yes`)** | **157.7 µs** | **0.315 ns/pair** | 0.386 ns/pair | 1.16× | **Blood is 11.5% faster** |
| **Blood scalar (`@derive(std.SoA)`)** | **600.9–615.1 µs** | **1.202–1.230 ns/pair** | — | — | **1.48× faster than Rust scalar (`-O`)** |
| Rust scalar (`-O`) | 908.2 µs | 1.816 ns/pair | — | — | Scalar parity reference |
| Rust scalar (`-O -C overflow-checks=yes`) | 664.3 µs | 1.329 ns/pair | — | — | — |

---

## 3. Spike 1B — Parallel 256-Chunk Meshing (`PoolTasks`, 16×16×256 Voxels)

Workload: **256 deterministic 16×16×256 chunks** (16,777,216 voxels; layered bedrock/stone/3D caves/ore/dirt/grass).
Exact parity between Blood and Rust: **`3,983,172` quads emitted**, checksum **`13914307637153813965`**.
Allocation & memory safety gates: **`@budget(max_heap_allocs: 0)`** on worker batch, **`max_worker_allocs = 0`** measured via `std.perf.heap_allocs()` per worker, and verified under **`BLOOD_RT_SCRUB=1`**.
Rust baseline uses a **persistent `std::sync::Barrier` thread pool** (zero per-rep thread spawn overhead) with identical pre-allocated per-worker `Vec<Quad>` reuse.

| Threads (`BLOOD_THREADS`) | Blood `PoolTasks` best (`ms`) | Blood `PoolTasks` mean (`ms`) | Rust `-O` persistent pool best (`ms`) | Rust `-O` persistent pool mean (`ms`) | Blood vs Rust (best) | Blood Scaling vs 1T |
|---:|---:|---:|---:|---:|---:|---:|
| **1** | **58.889 ms** | 60.688 ms | 53.423 ms | 55.545 ms | 1.10× | 1.00× |
| **2** | **30.340 ms** | 33.061 ms | 27.970 ms | 31.021 ms | 1.08× | 1.94× |
| **4** | **17.853 ms** | 22.990 ms | 15.682 ms | 21.184 ms | 1.14× | 3.30× |
| **8 (HT)** | **15.397 ms** | 17.974 ms | 12.994 ms | 15.821 ms | 1.18× | 3.82× |

*Note: Adding `requires blocks.len() == CHUNK_VOXELS` to `mesh_chunk_into` trimmed ~5% off single-thread runtime (`61.72 ms -> 58.89 ms`) and ~16% off 4-thread runtime (`21.17 ms -> 17.85 ms`). Under `BLOOD_RT_SCRUB=1` at 4 threads, `best_ms = 22.207 ms` with `max_worker_allocs = 0`.*

---

## 4. Spike 3 — `pkg/verify` DPOR Model Check of Chunk Locking & Cross-Chunk Pipe Transfers

All models verify 2 bidirectional cross-chunk pipe actors (`0 -> 1` moves 3 items, `1 -> 0` moves 4 items; `INITIAL_TOTAL = 20`) plus 1 concurrent auditor/reader actor, with preemption bound `8`.

| Model / Protocol | Engine | Verdict | Schedules | Steps | Runtime | Notes / Shrunk Replay Trace |
|---|---|---|---:|---:|---:|---|
| **Sharded `Mutex` (`.Ordered` fixed)** | `explore_dpor` | **PROVED (0 violations)** | 6 | 126 | **0.240 ms** | Canonical `min(src,dst) -> max(src,dst)`: 0 deadlocks, 0 dupes, 0 losses |
| Sharded `Mutex` (`.Ordered` fixed) | `explore_dfs` | PROVED | 6 | 126 | 0.048 ms | Exact 3! = 6 serializations |
| **Sharded `Mutex` (1-line `.DeadlockBug`)** | `explore_dpor` | **CAUGHT (`deadlock`)** | — | 10 (shrunk) | **0.050 ms** | `choices=[0,0,0,0,0,0,0,0,1,2]`, `replayed=true` (AB/BA lock cycle) |
| **Sharded `Mutex` (1-line `.RaceDupeBug`)** | `explore_dpor` | **CAUGHT (`conservation-violation-midflight`)** | — | 17 (shrunk) | **0.341 ms** | `replayed=true`: catches **+4 item dupe (`11 + 13 = 24 != 20`)** |
| **Immutable `Shared<Chunk>` RCU (`.VersionedCasRcu` fixed)** | `explore_dpor` | **PROVED (0 violations)** | **15** | **93** | **0.280 ms** | **2.53× fewer schedules than DFS** (0 deadlocks, 0 torn reads, 0 dupes/losses) |
| Immutable `Shared<Chunk>` RCU (`.VersionedCasRcu` fixed) | `explore_dfs` | PROVED | 38 | 246 | 0.172 ms | Reference full DFS exploration |
| **RCU Swap (1-line `.BlindStoreRace`)** | `explore_dpor` | **CAUGHT (`rcu-lost-update`)** | — | 5 (shrunk) | **0.033 ms** | `choices=[0, 1, 1, 0, 2]`, `replayed=true`: `final=(7, 13)`, expected `(11, 9)` |
| **RCU Swap (`.SplitChunkCasBug`)** | `explore_dpor` | **CAUGHT (`rcu-torn-snapshot`)** | — | 4 (shrunk) | **0.065 ms** | `choices=[0, 0, 1, 2]`, `replayed=true`: lock-free reader sees `17 != 20` |
| **Live `PoolTasks` `Shared<Mutex>` + `Shared<Snapshot>`** | Runtime (`BLOOD_RT_SCRUB=1`) | **PASSED** | — | 2,000 rounds | — | `final=(10, 10)`, `total=20`, `reader_ok=2000/2000`, 0 leaks |

---

## 5. Full Workspace Test Gate

Running `BLOOD_RT_SCRUB=1 blood test --release` at the `blood-spikes/` workspace root:
- **10/10 tests passed, 0 failed, 0 skipped, 0 refused**
- **0 lint findings** across all Spike 1 & Spike 3 `.blood` source files
