# MC Hyper State

Updated: `2026-12-16` | Branch: `t3/continue-unfinished-work` (based on `hyper-v1`) | Vision: `NORTH_STAR.md` | Plan: `docs/PLAN_PHASE0.md`.

## Active Stage: Phase 27 Complete (**`111/111` Straight Landed Worktree Wins, `0` Conflicts, `0` Stubs**) — 1.20.1 Forge FML3 Wire Codecs, Live Multi-Dim `.mca` Chunk Streaming on `/dim`, & Multi-Era `dropin-smoke` (`21 ms` RLCraft, `40 ms` ATM10)

Jon locked the full project vision on `2026-12-15`: **100% pure-Rust, zero-JVM Minecraft server rewritten for mods (10× faster)** with a **Rust MMT compatibility + Server Map auto-optimization layer** accepting **both `.jar` bytecode and `.java` source mods**, capable of dropping directly into any existing modpack folder (`1.7.10`–`26.x`) where **MC Hyper trumps existing performance mods** (keeping all `12/12` MC Hyper optimizers active while structurally suppressing overlapping perf Mixins and preserving mod IDs/dependencies).

### Completed Phases (111/111 parallel worktrees, 0 conflicts, 0 stubs)
- [x] **Phase 0–26 (`108/108`):** Full 8-crate pure-Rust zero-JVM workspace + Perpetual Toolshed + `README.md` checked Capability Map, **>2.5M real mod methods lifted across 6 eras (`1.12.2`–`26.2`) at `99.98%–100%`**, universal Anvil chunk + `level.dat` + `playerdata` + `BlockEntity` + `MultiDimWorld` decoding across **all 22 real worlds (`1.15`–`26.3`, `0` failures)** + multi-dimension parallel ticking + **37 ms surgical CoW `.mca` flush (`unexpected_diffs=0`)** + transactional `WorldSaveCoordinator`, ALL **12/12** structural optimization families (`F1–F12`), **MC Hyper Trumps** proven across **16 real multi-era modpacks** (`12/12` ON on every pack, `874` ATM10 & `120` RLCraft perf Mixins suppressed), **ALL `468` REAL ATM10 JARS (`934,800` native ELF `.o` symbols, `602.5 MB`) compiled cold in `45.4 s` (`3.5×` faster than Stock Java ATM10 boots once!) / warm `1.58 s` (`468/468` hits, `restarts=0`)**, direct W^X `.o` execution + `CachedObjectExecutor` wired into `DropInServer`, IR helper inliner & constant folder (`inline_pass.rs`), live `--auto-map` CLI (**RLCraft `180` jars -> `242,949` rows in `5.55 s` cold / `331 ms` warm**; **ATM10 `468` jars -> `486,472` rows in `8.82 s` cold**), live 20-TPS background ticker + `/tps` + `/profiler` + `/spark` (`18.6 ns/tick`), live protocol auto-detect serving `1.12.2` FML & `1.21.1` simultaneously, ATM10 `MCHREG01` content cache (`113 ms` warm), all `204` ATM10 KubeJS scripts (`119 ms`), AT/AW scan (`3,045` rules in `290 ms`), Bukkit/Spigot/Paper/Bungee/Velocity plugin bridge, and 2027 Dynamic Connectivity Islands (`16` hooked-up bases / `3,200` pipes / `32,768` slots in **`1.12 ms` p50**, `parity=EXACT`).
- [x] **Phase 27 Wave 27A (`mchyper-proto`):** Real Minecraft 1.20.1 (protocol `763`, Forge `\0FML3\0` + `forgeData` status JSON + `LoginPlay763S2C` `0x28` with named-root NBT codec + `KeepAlive` + `SystemChat`/`ChatCommand`) wire codecs (`wire_1_20_1.rs`, `6/6` strict proof tests).
- [x] **Phase 27 Wave 27C (`mchyper-server`):** Upgraded live `/dim <target>` portal travel in `VanillaSessionServer` with lazy `MultiDimWorld` chunk streaming (real `.mca` `ChunkDataPacket`s + BlockEntity hydration for Nether/End/custom dims) and unified multi-dimension atomic CoW flushing on `/save-all` (`multidim_live_chunks_e2e` 2/2 pass).
- [x] **Phase 27 Wave 27D (`tools/dropin-smoke.ts`):** Added `--protocol <767|340>`, `--fml`, `--test-dim`, `--live-tick`, and smart parent-derived pack labels — proven live in release mode on `dev-box`: **RLCraft 2.9.3 (`340/fml`, `OK(12/12)`, `21 ms`, `read_only=CLEAN`, `PASS`)** AND **ATM10 8.7 (`767/neoforge`, `OK(12/12)`, `40 ms`, `dim=nether`, `read_only=CLEAN`, `PASS`)**!

### Next Real-World Frontier (Phase 28 — Tri-Era Simultaneous Server `1.12.2` + `1.20.1` + `1.21.1`, Inlined AOT `.o`, Unified `PackRuntimePlan`, & 1.20.1 FML3 Probes)
- **Tri-Era Simultaneous Server (`mchyper-server`):** Auto-detect protocol `763` (`1.20.1` Forge `\0FML3\0`) alongside `340` (`1.12.2`) and `767` (`1.21.1`) on the exact same TCP port!
- **Inlined & Constant-Folded AOT `.o` Pipeline (`mchyper-aot`):** Wire `mchyper_ir::inline_pass::optimize_module` via `compile_batch_optimized_to_object` and prove smaller, bit-identical native `.o` execution via `LoadedObject`.
- **Unified `PackRuntimePlan` Pipeline (`mchyper-mmt`):** Orchestrate content cache, fingerprinted auto-map cache, KubeJS recipe patching, AT/AW merge, and Trumps coexistence in one deterministic read-only pass.
- **1.20.1 (`763/fml3`) Client & Smoke Probes (`tools/`):** Add `--protocol 763 --fml3` to `client-probe.ts` & `dropin-smoke.ts` to prove all three eras live!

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
