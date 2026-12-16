# MC Hyper State

Updated: `2026-12-16` | Branch: `t3/continue-unfinished-work` (based on `hyper-v1`) | Vision: `NORTH_STAR.md` | Plan: `docs/PLAN_PHASE0.md`.

## Active Stage: Phase 29 Complete (**`119/119` Straight Landed Worktree Wins, `0` Conflicts, `0` Stubs**) — `1.7.10`–`26.x` Wire Anchors, **`0.35 ms/chunk`** Pure-Rust BFS Lighting, Source RCON Server & Unified `PackRuntimePlan` Integration

Jon locked the full project vision on `2026-12-15`: **100% pure-Rust, zero-JVM Minecraft server rewritten for mods (10× faster)** with a **Rust MMT compatibility + Server Map auto-optimization layer** accepting **both `.jar` bytecode and `.java` source mods**, capable of dropping directly into any existing modpack folder (`1.7.10`–`26.x`) where **MC Hyper trumps existing performance mods** (keeping all `12/12` MC Hyper optimizers active while structurally suppressing overlapping perf Mixins and preserving mod IDs/dependencies).

### Completed Phases (119/119 parallel worktrees, 0 conflicts, 0 stubs)
- [x] **Phase 0–28 (`115/115`):** Full 8-crate pure-Rust zero-JVM workspace + Perpetual Toolshed + `README.md` checked Capability Map, **>2.5M real mod methods lifted across 6 eras (`1.12.2`–`26.2`) at `99.98%–100%`**, universal Anvil chunk + `level.dat` + `playerdata` + `BlockEntity` + `MultiDimWorld` decoding across **all 22 real worlds (`1.15`–`26.3`, `0` failures)** + live `/dim` `.mca` chunk streaming & atomic multi-dim CoW saves (`37 ms` flush, `unexpected_diffs=0`), ALL **12/12** structural optimization families (`F1–F12`), **MC Hyper Trumps** proven across **16 real multi-era modpacks** (`12/12` ON on every pack, `874` ATM10 & `120` RLCraft perf Mixins suppressed), **ALL `468` REAL ATM10 JARS (`934,800` native ELF `.o` symbols, `602.5 MB`) compiled cold in `45.4 s` (`3.5×` faster than Stock Java ATM10 boots once!) / warm `1.58 s` (`468/468` hits, `restarts=0`)**, direct W^X `.o` execution + `CachedObjectExecutor` + IR helper inliner (`55 B` native ELF, `50` cases `parity=EXACT`), unified 7-stage `PackRuntimePlan` (**RLCraft `180` mods: `815 ms` cold -> `303 ms` warm**), live `--auto-map` CLI (**RLCraft `242,949` rows in `5.55 s`/`331 ms`**, **ATM10 `486,472` rows in `8.82 s`**), live tri-era `dropin-smoke` (`1.12.2` FML `19 ms`, `1.20.1` FML3 `50 ms`, `1.21.1` NeoForge `/dim nether` `40 ms`, all `read_only=CLEAN`), live 20-TPS ticker + `/tps` + `/profiler` + `/spark` (`18.6 ns/tick`), Bukkit/Spigot/Paper/Bungee/Velocity plugin bridge, and 2027 Dynamic Connectivity Islands (`16` hooked-up bases / `3,200` pipes / `32,768` slots in **`1.12 ms` p50**, `parity=EXACT`).
- [x] **Phase 29 Wave 29A (`mchyper-proto`):** Full `1.7.10`–`26.x` `ProtocolEra` classifier + strict fail-closed wire codecs for **1.7.10 (protocol `5`, FML, `i8` dim, 3×`i32` spawn, `i32` keepalive, zero compression)** and **26.x (`>= 770`, modern Config `ClientInfo`)** (`era_anchors.rs`, `6/6` tests in `0.00 s`).
- [x] **Phase 29 Wave 29B (`mchyper-server`):** Wired 7-stage `prepare_dropin_runtime_plan` & fingerprinted auto-map disk cache hit tracking directly into `pack_runner.rs` (`57/57` `mchyper-server` tests pass, zero pack writes).
- [x] **Phase 29 Wave 29C (`mchyper-world`):** Pure-Rust packed 4-bit nibble `SkyLight` & `BlockLight` two-phase BFS engine (`lighting.rs`) — bit-exact incremental torch/roof/80-step churn parity (zero ghost light) and **`349.2 µs/chunk` (`0.35 ms/chunk` = `2,864 chunks/s` single-core!)** in release mode (`5.59 ms` for 16 terrain chunks).
- [x] **Phase 29 Wave 29D (`mchyper-server`):** Pure-Rust zero-dependency Source RCON admin server & client (`rcon.rs`) with `<= 64 KiB` fail-closed framing, `constant_time_eq` auth, and live `VanillaSessionServer` `/tps` + `/profiler` + `/status` routing (`rcon_e2e` 2/2 pass).

### Next Real-World Frontier (Phase 30 — 5-Era Simultaneous Live Server `1.7.10`–`26.x`, Live CLI `--rcon-bind`, Parallel 1,024-Chunk Gen+Light Showcase, & Updated Head-to-Head Bench Receipts)
- **Live Source RCON CLI (`mchyper-server`):** Expose `--rcon-bind` & `--rcon-password` on `mchyper-server --serve` and prove live binary RCON control.
- **5-Era Simultaneous Live Server + Real Lighting Telemetry (`mchyper-server`):** Serve `1.7.10` (`5`), `1.12.2` (`340`), `1.20.1` (`763`), `1.21.1` (`767`), AND `26.x` (`775`) simultaneously on the same TCP port AND drive real incremental `lighting.rs` updates recording live `lighting_us` in `/profiler`!
- **Parallel Multi-Core 1,024-Chunk Terrain Gen + Full SkyLight/BlockLight Pipeline (`mchyper-world`):** Beat Stock Vanilla (`38 s`), Stock ATM10 (`87 s`), and Calcite (`6.0 s`) by orders of magnitude with bit-exact parallel determinism!
- **Refreshed Head-to-Head Pure-Rust vs Stock Benchmark Harness (`tools/bench-rust.ts`):** Capture cold/warm AOT, 16-base scaling, and gen+light receipts cleanly.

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
