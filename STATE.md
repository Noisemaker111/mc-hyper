# MC Hyper State

Updated: `2026-12-16` | Branch: `t3/continue-unfinished-work` (based on `hyper-v1`) | Vision: `NORTH_STAR.md` | Plan: `docs/PLAN_PHASE0.md`.

## Active Stage: Phase 19 Complete (`80/80` Straight Worktree Wins) — 64-Jar ATM10 O(1) AOT Manifest (60,277 Symbols / 88 ms Warm), Live Multiplayer Survival, FE/Fluid/Redstone Capabilities & Unified Pack Doctor

Jon locked the full project vision on `2026-12-15`: **100% pure-Rust, zero-JVM Minecraft server rewritten for mods (10× faster)** with a **Rust MMT compatibility + Server Map auto-optimization layer** accepting **both `.jar` bytecode and `.java` source mods**, capable of dropping directly into any existing modpack folder (`1.7.10`–`26.x`) where **MC Hyper trumps existing performance mods** (keeping all `12/12` MC Hyper optimizers active while structurally suppressing overlapping perf Mixins and preserving mod IDs/dependencies).

### Completed Phases (80/80 parallel worktrees, 0 conflicts, 0 stubs)
- [x] **Phase 0–18:** Full 8-crate pure-Rust zero-JVM workspace + Perpetual Toolshed + `README.md` checked Capability Map, **>2.5M real mod methods lifted across 6 eras (`1.12.2`–`26.2`) at `99.98%–100%`**, universal Anvil chunk + `level.dat` + `playerdata` decoding across **all 22 real worlds (`1.15`–`26.3`, `0` failures)** + multi-dimension parallel ticking + **37 ms surgical CoW `.mca` flush on real ATM10 `r.0.0.mca` (`1,021` untouched chunks, `unexpected_diffs=0`)**, ALL **12/12** structural optimization families (`F1–F12`), **MC Hyper Trumps** proven across **16 real multi-era modpacks** (`12/12` ON on every pack, `874` ATM10 & `120` RLCraft perf Mixins suppressed while preserving all `468`/`180` mod identities), ATM10 `MCHREG01` content cache (**cold `1.38 s` -> warm `113 ms`** for `52,467` blocks / `73,025` items / `80,328` recipes / `11,607` tags / `26` dims), real ATM10 AT/AW scan (`233` AT + `27` AW -> `3,045` merged rules across `1,073` classes in `290 ms`), live NeoForge (`16 ms`) & Fabric (`17 ms`) TCP probes, live conservation container GUI + `NativeModExecutor`, Bukkit/Spigot/Paper/Bungee/Velocity plugin bridge, and 2027 Dynamic Connectivity Islands (`16` hooked-up bases / `3,200` pipes / `32,768` slots in **`1.12 ms` p50**, `0` dupes, `parity=EXACT`).
- [x] **Phase 19 Wave 19A (`mchyper-server`):** Live 2-player multiplayer survival visibility (`PlayerInfoUpdate/Remove`, `SpawnEntity`, `TeleportEntity` movement broadcast, public `ChatMessage` broadcast, `SetHealth`, `SetExperience`, `UpdateTime`) + `playerdata/<uuid>.dat` load & atomic CoW save preserving `neoforge:attachments` & `ForgeData` bit-identically (`unexpected_diffs=0`).
- [x] **Phase 19 Wave 19B (`mchyper-mmt`):** Read-only `pack_config.rs` inspector + unified `pack_doctor` — scanned real **ATM10 8.7 (`1,234` config files, `204` KubeJS server scripts, `180` recipe hooks, `3,045` AT rules, `27` AW files in `681 ms`)** and **RLCraft 2.9.3 (`1,656` config files in `203 ms`)**.
- [x] **Phase 19 Wave 19C (`mchyper-jvmrt`):** Complete NeoForge/Forge/Fabric modded capability trifecta in pure-Rust C-ABI (`540..=563`: `IEnergyStorage` FE/RF, `IFluidHandler` mB tanks, Redstone + BlockEntity dirty-wake) — 500-tick Generator -> Cable -> Redstone-Gated Fluid/Item Machine proof conserving `100,000 FE`, `8,000 mB`, and `500` items with `dupes=0, losses=0`.
- [x] **Phase 19 Wave 19D (`mchyper-aot`):** Persistent O(1) `AotSymbolManifest` (`MCHAOT01` + `.syms` sidecars) over parallel-compiled `.o` objects — proven live on **64 real ATM10 jars: `60,277` native mod symbols (`37.85 MB` valid ELF `.o`) compiled in `6.28 s` cold and reloaded in `88 ms` warm (`64/64` cache hits, `110 µs` per 800 O(1) lookups)**!

### Next Real-World Frontier (Phase 20+ Full-Stack Drop-In Integration, Native FE/Fluid/Item Machine Execution & KubeJS Recipe Patcher)
- **Native Cranelift FE/Fluid/Item/Redstone Machine Pipeline + 128/468-Jar ATM10 AOT (`mchyper-aot`):** Execute the full powered/fluid/redstone/item modded machine loop in compiled x86-64 code via `NativeModExecutor` & scale parallel `.o` manifest compilation across the full ATM10 corpus.
- **Dual-Frontend FE/Fluid/Redstone Lowering Parity (`mchyper-ir`):** Lower `IEnergyStorage`/`IFluidHandler`/Redstone calls to identical canonical hooks `540..=563` across both `.java` source and `.class` bytecode.
- **Pure-Rust KubeJS Server-Script Recipe Patcher (`mchyper-mmt`):** Parse and apply `event.remove` / `event.shaped` / `event.shapeless` / `event.smelting` from real modpack `kubejs/server_scripts/*.js` onto `PackContentRegistry`.
- **Full-Stack Drop-In Integration (`mchyper-server`):** Wire `--multiplayer`, `compile_pack_with_manifest`, and unified AT/AW/config/KubeJS diagnostics into one cohesive CLI + full-stack E2E proving every subsystem together.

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
