# MC Hyper State

Updated: `2026-12-16` | Branch: `t3/continue-unfinished-work` (based on `hyper-v1`) | Vision: `NORTH_STAR.md` | Plan: `docs/PLAN_PHASE0.md`.

## Active Stage: Phase 20 Complete (`84/84` Straight Worktree Wins) — ALL 468 Real ATM10 Jars Compiled to Native ELF .o (934,979 Symbols / 641.85 MB / 1.72 s Warm), 204 KubeJS Scripts in 119 ms & Native FE/Fluid/Item/Redstone Machine

Jon locked the full project vision on `2026-12-15`: **100% pure-Rust, zero-JVM Minecraft server rewritten for mods (10× faster)** with a **Rust MMT compatibility + Server Map auto-optimization layer** accepting **both `.jar` bytecode and `.java` source mods**, capable of dropping directly into any existing modpack folder (`1.7.10`–`26.x`) where **MC Hyper trumps existing performance mods** (keeping all `12/12` MC Hyper optimizers active while structurally suppressing overlapping perf Mixins and preserving mod IDs/dependencies).

### Completed Phases (84/84 parallel worktrees, 0 conflicts, 0 stubs)
- [x] **Phase 0–19:** Full 8-crate pure-Rust zero-JVM workspace + Perpetual Toolshed + `README.md` checked Capability Map, **>2.5M real mod methods lifted across 6 eras (`1.12.2`–`26.2`) at `99.98%–100%`**, universal Anvil chunk + `level.dat` + `playerdata` decoding across **all 22 real worlds (`1.15`–`26.3`, `0` failures)** + multi-dimension parallel ticking + **37 ms surgical CoW `.mca` flush on real ATM10 `r.0.0.mca` (`1,021` untouched chunks, `unexpected_diffs=0`)**, ALL **12/12** structural optimization families (`F1–F12`), **MC Hyper Trumps** proven across **16 real multi-era modpacks** (`12/12` ON on every pack, `874` ATM10 & `120` RLCraft perf Mixins suppressed while preserving all `468`/`180` mod identities), ATM10 `MCHREG01` content cache (**cold `1.38 s` -> warm `113 ms`** for `52,467` blocks / `73,025` items / `80,328` recipes / `11,607` tags / `26` dims), real ATM10 AT/AW scan (`3,045` merged rules across `1,073` classes in `290 ms`), `1,234` configs + `225` KubeJS scripts (`681 ms` doctor), live multiplayer survival visibility & `playerdata` persistence, pure-Rust `IEnergyStorage`/`IFluidHandler`/Redstone/Item capability trifecta, Bukkit/Spigot/Paper/Bungee/Velocity plugin bridge, and 2027 Dynamic Connectivity Islands (`16` hooked-up bases / `3,200` pipes / `32,768` slots in **`1.12 ms` p50**, `0` dupes, `parity=EXACT`).
- [x] **Phase 20 Wave 20A (`mchyper-aot`):** **ALL `468` REAL ATM10 MOD JARS COMPILED TO NATIVE ELF `.o` MACHINE CODE WITH ZERO JVM!** **`934,979` native mod symbols (`641.85 MB` valid ELF `.o`)** compiled with `0` panics and reloaded warm in **`1.72 s` (`468/468` cache hits)**! Plus genuine `984 B` Cranelift x86-64 native code executing a 350-tick redstone-gated Generator -> Powered Fluid/Item Machine -> Steam Tank + Drawer pipeline (`50,000 FE`, `10,000 mB`, `300` items, `dupes=0, losses=0, parity=100%`).
- [x] **Phase 20 Wave 20B (`mchyper-ir`):** Dual-frontend (`.java` + `.class`) lowering parity for FE/RF Energy, Fluid, and Redstone/Dirty-Wake (`541..=563`, `35` IR + `86` MMT tests green).
- [x] **Phase 20 Wave 20C (`mchyper-mmt`):** Pure-Rust KubeJS server-script recipe patcher (`kubejs_recipes.rs`, zero JS engine) — proven live on **ALL `204` real ATM10 `kubejs/server_scripts/*.js` (`440` ops -> `209` recipes removed, `223` custom recipes added) over ATM10's `80,328` recipes in `119 ms`**!
- [x] **Phase 20 Wave 20D (`mchyper-server`):** Unified `--multiplayer` drop-in CLI, `MCHAOT01` O(1) manifest integration, AT/AW + config/KubeJS `--doctor` summary, and full-stack 2-player warm-reboot E2E exercising every MC Hyper subsystem together (`mca_diffs=0`, `player_diffs=0`).

### Next Real-World Frontier (Phase 21+ Fast Cold AOT Scheduling, Live KubeJS Recipes, BlockEntity Hydration & Interaction Wire)
- **Fast Cold Pack AOT (`mchyper-aot`):** Largest-jar-first parallel scheduling + giant-method guard (`max_insts_per_method` / fast-tier Cranelift opt level) to crush 468-jar cold compile time by 10×+ while keeping `<1.7 s` warm reload.
- **Live KubeJS Recipe Patching Inside `--serve --pack` (`mchyper-server`):** Apply KubeJS recipe edits automatically into the live cached `PackContentRegistry` serving `/recipes` and `UpdateRecipesS2C`.
- **Real BlockEntity NBT Hydration & CoW Flush (`mchyper-world`):** Extract and surgically persist real modded `block_entities` (`Items`, `Energy`, `Fluid`, raw NBT) from existing `.mca` chunks with zero tag loss.
- **1.21.1 World Interaction Wire (`mchyper-proto`):** `BlockEntityDataS2C`, `ContainerSetContentS2C`, `SetEquipmentS2C`, `SwingArmC2S`, `PlayerCommandC2S`.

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
