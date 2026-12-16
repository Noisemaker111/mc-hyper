# MC Hyper State

Updated: `2026-12-15` | Branch: `t3/continue-unfinished-work` (based on `hyper-v1`) | Vision: `NORTH_STAR.md` | Plan: `docs/PLAN_PHASE0.md`.

## Active Stage: Phase 6 Complete (`28/28` `$0` Ember Wins) -> Phase 7 Launching (Real Vanilla 1.21.1 Client Protocol + Pure-Rust Object Heap & MC API Thunks)

Jon locked the full project vision on `2026-12-15`: **100% pure-Rust, zero-JVM Minecraft server rewritten for mods (10× faster)** with a **Rust MMT compatibility + Server Map auto-optimization layer** accepting **both `.jar` bytecode and `.java` source mods**.

### Completed Phases (28/28 parallel `$0` Ember worktrees, 0 conflicts, 0 stubs)
- [x] **Phase 0–5:** Full 8-crate pure-Rust zero-JVM workspace + Perpetual Toolshed (`cargo-sift`, `crate-shovel`, `mod-scoop`, `aot-bucket`, `parity-diff`, `native-check`, `land`, `src-index`, `gen-layouts`, `bench-rust`), `1,048,928/1,048,928` bit-identical bytecode `ShapeHash`, real `.mca` + NBT codec (`15,876` ATM10 chunks / `12.66M` tags `0` diffs), compressed live TCP chunk streaming (`25` Vanilla chunks in `373 ms`), Mixin weaver & unified EventBus, and live `.jar`/`.java` Cranelift JIT execution inside `mchyper-server`.
- [x] **Phase 6 Wave 6A (`mchyper-jvmrt`):** Zero-alloc inline `Positions::Single | Many` `IndexedVec` — release `live_mod_e2e` `339 µs -> 63 µs` (`5.38×`), `host_abi_proof` `N=4,000` `6.06×`, `N=10,000` `9.10×` over LLVM-vectorized Rust linear scan.
- [x] **Phase 6 Wave 6B (`mchyper-ir`):** Broad JVM bytecode lifter (`fields`, `arrays`, `switches`, `invokedynamic`, `l/f/d`, exception handlers) — lifted **`968,420` real ATM10 methods (`>99.9%` of unique coded methods across 468 jars) in `8.74 s`** with **`263/263` (`100%`) ATM10 Server Map fixed-row `corpus_hits`** and `200` F1 loops auto-rewritten!
- [x] **Phase 6 Wave 6C (`mchyper-world`):** Pure-Rust parallel procedural Overworld terrain generator + Anvil `.mca` writer — **`1,024` full 24-section chunks (`36.66M` non-air blocks) in `78 ms`** (`0` diffs on `real_save_audit`).
- [x] **Phase 6 Wave 6D (`mchyper-server`):** Multi-player concurrent live TCP `BlockUpdate` broadcast (both uncompressed `42.5 ms` and compressed streaming `35.9 ms` 2-player E2E).
- [x] **Unified Release Receipt (`results/20261216-pure-rust-milestone-receipt.json`):** `4 ms` / `2.38 MB` bare cold boot (`716.8 ms` 2,809-chunk Vanilla load), `0–1 µs` empty ticks, `1.92 s` Vanilla save audit (`2,809` chunks / `1.58M` tags, `0` diffs), `8.74 s` 468-jar ATM10 corpus lift (`968,420` methods, `263/263` hits).

### Phase 7 (Next Wave — Real Unmodified Vanilla 1.21.1 Client Join + Pure-Rust Object Heap & MC API Thunks)
- **Wave 7A (`mchyper-proto`):** Exact 1.21.1 Configuration packets (`KnownPacks` `0x0E`, `RegistryData` `0x07`, `UpdateTags` `0x0D`), exact 1.21.1 `PlayLogin` (`0x2B`) wire layout, `PlayerAction` (block break), `UseItemOn` (block place), `ChatMessage` / `SystemChatMessage`.
- **Wave 7B (`mchyper-jvmrt`):** Pure-Rust garbage-collected/arena JVM object heap (`ObjectHeap` with class IDs, field slots, `String`/`HashMap`/`ArrayList` runtime objects, virtual dispatch table, and `BlockPos`/`ItemStack`/`Level` Minecraft API thunks exposed over `extern "C"` host hooks).
- **Wave 7C (`mchyper-world`):** Real block-entity ticking registry (furnace/pipe/chest ticks), BFS sky/block light propagator (`0..15`), and fluid/redstone neighbor-update scheduler with 10k-step invariant fuzzing.
- **Wave 7D (`mchyper-server`):** Wire procedural terrain fallback for fresh `--world` dirs + full 1.21.1 Configuration/RegistryData join sequence + live `PlayerAction` break / `UseItemOn` place / chat broadcast + real unmodified Vanilla 1.21.1 protocol wire-compliance E2E test!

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
