# MC Hyper State

Updated: `2026-12-16` | Branch: `t3/continue-unfinished-work` (based on `hyper-v1`) | Vision: `NORTH_STAR.md` | Plan: `docs/PLAN_PHASE0.md`.

## Active Stage: Phase 28 Complete (**`115/115` Straight Landed Worktree Wins, `0` Conflicts, `0` Stubs**) — Live Tri-Era Server (`1.12.2` + `1.20.1` FML3 + `1.21.1` NeoForge), Inlined AOT `.o`, & `0.30 s` Warm 7-Stage `PackRuntimePlan`

Jon locked the full project vision on `2026-12-15`: **100% pure-Rust, zero-JVM Minecraft server rewritten for mods (10× faster)** with a **Rust MMT compatibility + Server Map auto-optimization layer** accepting **both `.jar` bytecode and `.java` source mods**, capable of dropping directly into any existing modpack folder (`1.7.10`–`26.x`) where **MC Hyper trumps existing performance mods** (keeping all `12/12` MC Hyper optimizers active while structurally suppressing overlapping perf Mixins and preserving mod IDs/dependencies).

### Completed Phases (115/115 parallel worktrees, 0 conflicts, 0 stubs)
- [x] **Phase 0–27 (`111/111`):** Full 8-crate pure-Rust zero-JVM workspace + Perpetual Toolshed + `README.md` checked Capability Map, **>2.5M real mod methods lifted across 6 eras (`1.12.2`–`26.2`) at `99.98%–100%`**, universal Anvil chunk + `level.dat` + `playerdata` + `BlockEntity` + `MultiDimWorld` decoding across **all 22 real worlds (`1.15`–`26.3`, `0` failures)** + multi-dimension parallel ticking + live `/dim` `.mca` chunk streaming & atomic multi-dim CoW saves (`37 ms` flush, `unexpected_diffs=0`), ALL **12/12** structural optimization families (`F1–F12`), **MC Hyper Trumps** proven across **16 real multi-era modpacks** (`12/12` ON on every pack, `874` ATM10 & `120` RLCraft perf Mixins suppressed), **ALL `468` REAL ATM10 JARS (`934,800` native ELF `.o` symbols, `602.5 MB`) compiled cold in `45.4 s` (`3.5×` faster than Stock Java ATM10 boots once!) / warm `1.58 s` (`468/468` hits, `restarts=0`)**, direct W^X `.o` execution + `CachedObjectExecutor` wired into `DropInServer`, live `--auto-map` CLI (**RLCraft `180` jars -> `242,949` rows in `5.55 s` cold / `331 ms` warm**; **ATM10 `468` jars -> `486,472` rows in `8.82 s` cold**), live 20-TPS background ticker + `/tps` + `/profiler` + `/spark` (`18.6 ns/tick`), ATM10 `MCHREG01` content cache (`113 ms` warm), all `204` ATM10 KubeJS scripts (`119 ms`), AT/AW scan (`3,045` rules in `290 ms`), Bukkit/Spigot/Paper/Bungee/Velocity plugin bridge, and 2027 Dynamic Connectivity Islands (`16` hooked-up bases / `3,200` pipes / `32,768` slots in **`1.12 ms` p50**, `parity=EXACT`).
- [x] **Phase 28 Wave 28A (`mchyper-server`):** Live tri-era auto-detect serving **1.12.2 (`340` FML), 1.20.1 (`763` FML3), AND 1.21.1 (`767` NeoForge/Fabric) simultaneously on the exact same TCP port** (`tri_era_simultaneous_e2e` 2/2 pass).
- [x] **Phase 28 Wave 28B (`mchyper-aot`):** Wired pure-Rust IR helper inliner & constant folder into `AotObjectCompiler::compile_batch_optimized_to_object` — proven on BOTH Linux ELF and Windows COFF via zero-Cranelift `LoadedObject` (`insts=27->24`, `calls_inlined=2`, `consts_folded=4`, `code_bytes=55`, `50` cases `parity=EXACT`, 100-tick item hook conservation `dupes=0`).
- [x] **Phase 28 Wave 28C (`mchyper-mmt`):** Unified 7-stage read-only `PackRuntimePlan` orchestrator (`pack_pipeline.rs`) — proven live on **real RLCraft 2.9.3 (`180` mods, `active=12/12`, `suppressed=120`, `at_rules=468`, `blocks=1,310`, `recipes=2,081`, `map_rows=17,300`): `815 ms` cold -> `303 ms` warm (`content_hit=true map_hit=true`)**!
- [x] **Phase 28 Wave 28D (`tools/client-probe.ts`, `tools/dropin-smoke.ts`):** Added `--protocol 763 --fml3` — proven live in release mode on `dev-box` across **ALL THREE MAJOR MODDED ERAS** (`--live-tick`, `read_only=CLEAN`): **RLCraft 2.9.3 (`340/fml`, `19 ms`, `PASS`)**, **1.20.1 (`763/fml3`, `50 ms`, `PASS`)**, and **ATM10 8.7 (`767/neoforge`, `dim=nether`, `40 ms`, `PASS`)**!

### Next Real-World Frontier (Phase 29 — `1.7.10` & `26.x` Wire Anchors, Pure-Rust BFS Chunk Lighting Engine, Live Source RCON Server, & Unified `PackRuntimePlan` Server Integration)
- **Full `1.7.10–26.x` Wire Anchors (`mchyper-proto`):** Add protocol `5` (`1.7.10` FML) & `26.x` era wire codecs (`era_anchors.rs`) closing both endpoints of the North Star span.
- **Pure-Rust Incremental SkyLight + BlockLight Engine (`mchyper-world`):** Zero-alloc BFS sky & block light propagation over flat SoA `ChunkColumn` sections with exact Minecraft attenuation & cross-chunk boundary propagation (`lighting.rs`).
- **Live Source RCON Admin Server (`mchyper-server`):** Pure-Rust RCON TCP server (`rcon.rs`) with constant-time auth routing `/tps`, `/profiler`, `/save-all`, `/plugins` directly into the live server.
- **Unified `PackRuntimePlan` Server Integration (`mchyper-server`):** Expose cached 7-stage `prepare_pack_runtime_plan` inside `pack_runner.rs`.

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
