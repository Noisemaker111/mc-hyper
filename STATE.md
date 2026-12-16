# MC Hyper State

Updated: `2026-12-15` | Branch: `t3/continue-unfinished-work` (based on `hyper-v1`) | Vision: `NORTH_STAR.md` | Plan: `docs/PLAN_PHASE0.md`.

## Active Stage: Phase 8 Complete (`36/36` `$0` Ember Wins) — Ready for Phase 9 (F6–F12 Passes + Real Unmodified Mod Execution & Live Client Join)

Jon locked the full project vision on `2026-12-15`: **100% pure-Rust, zero-JVM Minecraft server rewritten for mods (10× faster)** with a **Rust MMT compatibility + Server Map auto-optimization layer** accepting **both `.jar` bytecode and `.java` source mods**.

### Completed Phases (36/36 parallel `$0` Ember worktrees, 0 conflicts, 0 stubs)
- [x] **Phase 0–6:** Full 8-crate pure-Rust zero-JVM workspace + Perpetual Toolshed (`cargo-sift`, `crate-shovel`, `mod-scoop`, `aot-bucket`, `parity-diff`, `native-check`, `land`, `src-index`, `gen-layouts`, `bench-rust`), `968,420` real ATM10 methods lifted (`>99.9%` unique coded methods, `263/263` Server Map ceiling), `1,048,928` bit-identical bytecode hashes, `15,876` ATM10 & `2,809` Vanilla `.mca` chunks audited `0` diffs, `78 ms` 1,024-chunk terrain gen, compressed live TCP chunk streaming, 2-player live broadcast, and zero-alloc `IndexedVec` (`6.06×–9.10×` release).
- [x] **Phase 7:** Exact Vanilla 1.21.1 Configuration (`KnownPacks`, all 5 anonymous-NBT `RegistryData`, `UpdateTags`) + Play gameplay packets, pure-Rust JVM `ObjectHeap` + `VTable` + cycle-safe GC + `BlockPos`/`ItemStack`/`HashMap` C-ABI thunks, BFS lighting + furnace/pipe/chest sim + 10k conservation fuzzer, and fresh procedural world `--generate-world` (`49` chunks in `14 ms`, `0` diffs).
- [x] **Phase 8 Wave 8A (`mchyper-ir`):** Content-addressed 468-jar Pack IR Cache (`26.68 MB` for all `968,420` ATM10 methods; incremental rebuild reuses `468/468` unchanged JARs; loads in `85 ms` and queries any pattern across all 468 mods in **`2.0 ms`** — `596` F1, `45,201` F4, `81,746` pure).
- [x] **Phase 8 Wave 8B (`mchyper-mmt`):** Structural F2 (`7.16×` dirty-subgraph reduction), F3 (`80×` notify coalescing), F4 (`2.80×` direct NBT+lock-safe slot routing), and F5 (`95.1%` idle/full pipe polls skipped, `4.51×` faster) — all **100% bit-identical** across 5,000 weird-state steps each.
- [x] **Phase 8 Wave 8C (`mchyper-world`):** 2027 Dynamic Connectivity Islands (Union-Find wired-chunk islands + deterministic cross-island Ender/Flux barrier) — **10,000 island-ticks & `30,144` cross-island transfers 100% bit-identical** to sequential, `0` dupes/losses, **`2.24×` real multi-core scaling**.
- [x] **Phase 8 Wave 8D (`mchyper-server`):** Flagship **4-Base Hooked-Up Chaos Benchmark** (`4` bases, `800` pipes, `8,192` drawer slots, `64` powered/processing/crafting machines, `160` entities, `16` cross-base links, `202,671` live items) — **`0` dupes, `0` losses, `parity=EXACT`**, **`195 µs` p50 / `435 µs` p95** (`6.48×` faster than single-core Rust; vs Stock ATM10's `207,000–268,000 µs` single-base spikes) + full Vanilla 1.21.1 live TCP Configuration/break/place/chat E2E.

### Next Stage: Phase 9 — F6–F12 Optimization Families + Real ATM10 4-Base Stock Comparison + Real Unmodified Mod Execution
- Add **F6–F12** structural families (section-palette bitmask skip for miners/quarries, incremental AE2/RS storage deltas, SoA kinetic belts, spatial mob-farm grids, trapped-mob path backoff, recipe hash index, Cranelift scalarization) and query our `2.0 ms` Pack IR Cache across all 468 ATM10 jars.
- Wire `ObjectHeap` + `mc_thunks` directly into Cranelift `mchyper-aot` to execute real lifted Pipez / Functional Storage classes natively on our pure-Rust heap with zero JVM.
- Run the automated 4-coordinate Stock ATM10 lived-in base meltdown builder (`tools/base/`) on `dev-box` for our real Stock 4-base vs MC Hyper showcase receipt, and connect an unmodified real Minecraft 1.21.1 client live over TCP.

### Completed Reference Assets (reused as stock baselines & Server Map data)
- **Server Map M1–M4 (`map/atm10-8.7.jsonl`):** `2,149` structural rows across `468` ATM10 jars (`7/7` expect cases), `352/714` F1 rows planned (`5/5` Pipez & Functional Storage expect cases), `tools/map/{scan,inspect,exercise,fix,show}.ts`, `ShapeHash` bit-exact across TS & Java (`37/37` fixtures + `54/54` ATM10 methods).
- **Lived-in ATM10 Base (`tools/base/`):** live-proven on ATM10 8.7 (`results/20261215-214632-pack-atm10-8.7-lived-in-stock-prof.jsonl`: `200/200` pipes connected, `64/64` drawers linked + AE2 import working, `76 ms` quiet p50 -> `207–268 ms` p50 action spikes, `2.4 s` max click).
- **Archived Java Add-On (`agent/`):** G1 mixin-safe tracking + F1 indexed-list rewrite (`35/35` tests across JDK 8/17/21/25, vanilla 1.21.1 oracle `SAME`). Kept as reference/comparison baseline; new server & MMT runtime is 100% Rust.

## Reference Baselines (`1,024` new chunks, quiet 8-vCPU)

| server | chunk gen | start-up | peak RAM | notes |
| --- | --- | --- | --- | --- |
| Calcite 26.4 | `5.9–6.1 s` | `<1 s` | `0.3 GB` | Rust vanilla bar (no mods, AGPL ref only) |
| Vanilla 1.21.1 | `37.5–38.7 s` | `16–18 s` | `1.1 GB` | ATM10 base version |
| ATM10 8.7 (468 mods) | `86–88 s` | `151–166 s` | `8.0–8.5 GB` | Target to beat by ~10× in pure Rust |
