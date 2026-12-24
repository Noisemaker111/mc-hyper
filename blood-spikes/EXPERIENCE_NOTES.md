# Blood v0.0.19 Hands-On Experience Notes (MC Hyper Spikes 1 & 3)

Real lessons, compiler diagnostics, ownership ergonomics, performance findings, and sharp edges hit while writing, profiling, and benchmarking real MC Hyper server kernels in Blood `v0.0.19 (#5e13f0cd)` on the Linux build host (Intel Xeon E3-1270 v6, 4C/8T, AVX2/x86-64-v3, Ubuntu 24.04).

---

## 1. Big Wins

### 1.1 Safe `@derive(std.SoA)` + `std.simd.f64x4` Matches Hand-Tuned `unsafe` Rust AVX2
- Writing `trackXZ` with `@derive(Copy, Eq, std.SoA)` and `std.simd.f64x4` took **zero `unsafe`**, **zero raw pointers**, and **zero manual column boilerplate**.
- `Entity.SoA.view_of()` exposes contiguous `[f64]` / `[i32]` slices (`ev.x`, `ev.z`, `ev.range`) that pass directly into `std.simd.f64x4.load_slice(ev.x, idx)`.
- Disassembling with `blood profile spike1.main --fn sweep_simd --asm` confirmed textbook AVX2 lowering: `vsubpd`, `vmovupd`, `vminpd`, `vmulpd`, `vaddpd`, `vcmplepd`, `vmovmskpd`, and hardware `popcntq`.
- After hoisting bounds checks with 64-element window slices (see §2.1 below), Blood's safe SIMD kernel hit **0.281 ns/pair** (140.6 µs for 500k pairs), within **4.5%** of `mc-hyper`'s `unsafe` `_mm256_*` Rust AVX2 kernel (`0.269–0.271 ns/pair` with overflow checks off) and **11.5% faster** than Rust AVX2 with `-C overflow-checks=yes` (`0.315–0.318 ns/pair`).

### 1.2 Built-In Profiler (`blood profile --static` / `--asm`) Is a Superpower
- `blood profile spike1.main --static` ran in seconds with zero external setup, printed an L1I census, trap/bounds-check counts, AVX2 instruction counts, and pinpointed surviving loop bounds checks with exact fixes (`slice src[start..end] once before loop or add requires bound`).
- `blood profile spike1.main --fn sweep_simd --asm` immediately exposed 48 per-iteration bounds checks in our first draft, letting us cut `trackXZ` runtime from **0.499 ns/pair -> 0.281 ns/pair (1.77× speedup)** in one 4-line edit.

### 1.3 `pkg/verify` DPOR Caught Real Minecraft Concurrency Bugs in Sub-Millisecond Time
- Pure-Blood `verify.explore_dpor` + `verify.shrink_choices` + `verify.format_conc_failure` worked out of the box with `Dep { name: "verify", source: .Blood }`.
- Proved canonical lock-ordered sharded `Mutex` buckets (0.52 ms) and versioned-CAS immutable `Shared<RegionSnapshot>` RCU swaps (0.28 ms, **2.53× fewer schedules than DFS**).
- Caught **all four** injected 1-line concurrency bugs in **43–469 µs** each, automatically shrinking each to a minimal deterministic `choices: Vec<u16>` replay trace:
  1. AB/BA region lock deadlock (`89 µs`)
  2. Missing destination-chunk lock causing a **+4 item duplication exploit** (`chunk0=11 + chunk1=13 = 24 != 20`, `469 µs`)
  3. RCU blind-store lost pipe transfer (`43 µs`, shrunk to 5 steps)
  4. Split per-chunk CAS torn read by lock-free reader (`75 µs`, shrunk to 4 steps)
- **Architectural takeaway for MC Hyper:** DPOR immediately proved a subtle design flaw before writing a line of server code: per-chunk independent RCU CAS cannot give lock-free readers cross-chunk item conservation (a reader between the two CASes observes `17 != 20`). Cross-chunk transfers either need **region-root `Shared<Region>` CAS** or **canonically ordered region-bucket `Mutex`es**.

### 1.4 Tiny Binaries, Fast Incremental Checks, Built-In Zero-Alloc & Scrubbing Gates
- **Binary size:** `spike1` (with SoA, AVX2 SIMD, `PoolTasks` work-stealing runtime, perf counters, and Host stdio) is **390 KB** (already stripped) vs Rust's **4.43 MB** unstripped (**415 KB** stripped). Blood's release binary is smaller than even a stripped Rust binary.
- **Incremental loop:** Warm 1-line code edit `blood check` took **167 ms**; warm incremental native release `blood build` took **1.46 s**; cold `BLOOD_OBJ_CACHE=0` release build took **3.42 s**.
- **`@budget(max_heap_allocs: 0)` + `BLOOD_RT_SCRUB=1`:** Enforcing zero heap allocations per worker and running the entire test suite and binaries under `BLOOD_RT_SCRUB=1` (0xDD freed-memory scrubbing) required zero external sanitizers or allocator wrappers.

### 1.5 Sharp, Idiomatic Linter (`blood lint`)
- On our first compile, `blood lint` caught 4 genuinely useful issues with exact copy-pasteable fixes:
  - `lint[unwired_export]` — test-only helpers marked `pub` instead of `priv`.
  - `lint[manual_for_else]` — manual boolean search loop + `break` replaced with Blood's clean `let ok = for ... { if ... { break false } } else { true }`.
  - `lint[silent_try_discard]` & `lint[empty_catch_swallow]` — forced proper `IoError` propagation up to `main`.
  - `lint[large_copy_struct]` — flagged `@derive(Copy)` on our 104-byte `RcuWorld` state struct (limit 64 B), preventing silent memcpy overhead.

---

## 2. Sharp Edges & Friction Hit (Read This Before Porting MC Hyper!)

### 2.1 `@overflow(wrap)` Defeats LLVM Bounds-Check Hoisting on Unrolled SIMD Loads
- **What happened:** Putting `@overflow(wrap)` on `sweep_tile_precomp` made `i + 4`, `i + 8`, ..., `i + 60` wrapping (`add` without `nuw`). LLVM could no longer prove `i + 60 + 4 <= ex.len()`, leaving **48 bounds checks inside every 64-entity iteration** and costing **77% extra runtime** (`0.499` vs `0.281 ns/pair`).
- **Fix:** Remove `@overflow(wrap)` from the outer SIMD tile loop (keep checked index math so LLVM has `nuw`), add `requires te <= ex.len() && te <= ez.len() && te <= er.len() && te <= er2.len()`, and slice the 64-element window once per word:
  ```blood
  let ex64: [f64] = ex[i..i + 64u64]
  let ez64: [f64] = ez[i..i + 64u64]
  let er64: [f64] = er2[i..i + 64u64]
  ```
  All 16×3 inner `load_slice(ex64, 0/4/8/.../60)` calls then have constant offsets `< 64` and hoist cleanly!

### 2.2 Workspace `package.lock` Lives at the Workspace Root, Not Per-Member
- **What happened:** Adding `workspace.blood` above two packages that previously had a member-local `spike3-dpor-chunks/package.lock` caused `error: package.lock: external dependency needs blood pkg lock` even when running `blood check` inside `spike1-soa-meshing/` (which has no external deps!).
- **Fix:** Run `blood pkg lock` once at the workspace root and keep a single root `package.lock` (delete per-member `package.lock` files).

### 2.3 `blood lint` Without File Arguments Lints External Dependencies Too
- **What happened:** Running bare `blood lint` inside a package that depends on `pkg/verify` emitted 12 `advice` findings inside `.blood/pkgs/.../verify/*.blood` (e.g., `reverse_pop_drain`, `swappable_str_params`) and exited non-zero (`1`).
- **Fix:** Pass your own source files explicitly (`blood lint locking.blood rcu.blood runtime_shared.blood main.blood spike3_tests.blood`) when checking workspace crates with external dependencies.

### 2.4 Linear `Shared<T>` & Second-Class Closures Inside `fork { ... }`
- **Friction:** Closures are second-class in Blood, and closure-taking calls like `Shared.with_mutex(b0) { mut c0 => ... }` placed directly inside `fork { ... }` hit `unsupported:closure` (as documented in `traps.md`).
- **Pattern that works cleanly:** Move the worker body into a small `priv fn worker(move b0: Shared<Mutex<T>>, ...)` and call `fork { worker(move b0.share(), ...) }`. Every `Shared<T>` is `linear`, so forgetting `Shared.release(move s)` or `Shared.release_mutex(move m)` is a compile-time error — zero silent Arc reference leaks!

### 2.5 `pkg/verify` DPOR Harness Contract & Minor Formatter Quirk
- **DPOR subtle win:** On our first attempt at `.RaceDupeBug` (releasing `src` lock early while still holding `dst` lock), DPOR *passed* and rejected our test — because holding `dst` lock still serialized both bidirectional pipes! DPOR literally proved our buggy mutant couldn't race, forcing us to inject a genuine missing-`dst`-lock bug (which immediately reproduced a real +4 item dupe).
- **Harness rule:** Remember that `pick_choice` must prefer continuing the previous actor (`choices[step_idx - 1]`) when enabled so default runs add 0 preemptions, and blocked actors on deadlock must return their conflicting wait events in `ConcRunResult.pending`.
- **Minor upstream cosmetic bug in `pkg/verify`:** `verify.format_conc_failure` prints `obj` right next to `ConcAccess.*` with no separating space (e.g. `1ConcAccess.Rmw`). Harmless for parsing/testing, worth knowing when reading failure tables.

### 2.6 `@budget(max_heap_allocs: 0)` Placement Matters for Hot Loops
- Per `traps.md` and `blood guide perf`, `@budget(max_heap_allocs: 0)` emits TLS heap-deadline checks when a callee can cross compilation units (like `Vec.push`'s slow grow path) and suppresses automatic inlining. Keep `@budget(max_heap_allocs: 0)` on the outer worker batch / test wrapper (`mesh_worker_range_zero_alloc`, `sweep_simd_zero_alloc`) rather than on an inner per-voxel or per-4-entity leaf.

### 2.7 `BLOOD_THREADS` Controls `PoolTasks` Width Directly
- Setting `BLOOD_THREADS=1|2|4|8` at process launch controls `std.tasks.Tasks.width()` cleanly. Note that `par_for_chunks_mut(mut workers, 1u64, { w, mut slot => ... })` is the cleanest zero-allocation parallel worker pattern in Blood: pre-allocate `Vec<MeshWorker>` of length `Tasks.width()`, pass `mut workers.slice_mut(0, width)`, and each worker owns a disjoint `&mut` scratch buffer with zero atomics and zero locks on the hot loop.
