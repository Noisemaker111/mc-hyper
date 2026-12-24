# MC Hyper Blood Spikes (1 & 3)

> **Completed prototype spike (reference-only).** These Blood `v0.0.19` benchmarks are already folded into the active `blood-server/` workspace (`mc-world`, `mc-tick`). Make all live server edits in `blood-server/`, not here.

Working Blood `v0.0.19` prototypes benchmarking and verifying core MC Hyper server/client workloads before moving MC Hyper to pure Blood.

## Layout

- `workspace.blood` + `package.lock` — Unified Blood workspace locking `verify` (`v0.0.19`).
- `spike1-soa-meshing/` — **Spike 1**: `@derive(std.SoA)` `Entity`/`Player` tables running MC's double-precision `trackXZ` CIRCLE sweep with `std.simd.f64x4`, plus 256-chunk 16×16×256 parallel voxel meshing over `std.tasks.PoolTasks` with reusable per-worker buffers, `@budget(max_heap_allocs: 0)`, and `BLOOD_RT_SCRUB=1`.
- `spike3-dpor-chunks/` — **Spike 3**: `pkg/verify` DPOR model checking of sharded `Mutex` region-bucket chunk locking vs immutable `Shared<Chunk>` RCU swap for bidirectional cross-chunk pipe transfers (proving fixed protocols + catching injected 1-line deadlock/dupe/lost-update/torn-read mutants with shrunk replayable traces), plus a live `PoolTasks` `Shared<Mutex>` + `Shared<RegionSnapshot>` runtime test.
- `rust-ref/bench_spikes.rs` — Standalone matching Rust baseline (`rustc -O -C target-cpu=x86-64-v3`) implementing the exact same `trackXZ` kernel (`native/mchyper/src/track.rs`) and 256-chunk persistent-pool mesher.
- `RESULTS.md` — Exact measured timings, thread scaling, binary sizes, and DPOR stats on the Linux build host.
- `EXPERIENCE_NOTES.md` — Hands-on Blood `v0.0.19` lessons, diagnostics, bounds-hoisting wins, and sharp edges for follow-up MC Hyper Blood workers.

## Running on the Linux build host

```sh
export PATH="$HOME/.blood/bin:$PATH"
cd blood-spikes

# Type-check & run all 10 unit/DPOR/zero-alloc tests under release + 0xDD heap scrubbing
blood check
BLOOD_RT_SCRUB=1 blood test --release

# Build & run Spike 1 benchmarks across 1/2/4/8 threads
blood build spike1.main -o bin/spike1
./bin/spike1 track
for t in 1 2 4 8; do BLOOD_THREADS=$t ./bin/spike1 mesh; done

# Build & run Spike 3 DPOR proofs + mutant catches + live PoolTasks check
blood build spike3.main -o bin/spike3
BLOOD_RT_SCRUB=1 ./bin/spike3

# Matching Rust baseline
rustc -O -C target-cpu=x86-64-v3 rust-ref/bench_spikes.rs -o bin/bench_rust
./bin/bench_rust 4 track
for t in 1 2 4 8; do ./bin/bench_rust $t mesh; done
```
