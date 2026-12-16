# MC Hyper State

Updated: `2026-12-16` | Branch: `t3/continue-unfinished-work` (based on `hyper-v1`) | Vision: `NORTH_STAR.md` | Plan: `docs/PLAN_PHASE0.md`.

## Active Stage: Phase 13 Complete (`56/56` `$0` Ember Wins) — MC Hyper Trumps Precedence, Native Pipe Execution & Real 1.21.1 Desktop Join Wire

Jon locked the full project vision on `2026-12-15`: **100% pure-Rust, zero-JVM Minecraft server rewritten for mods (10× faster)** with a **Rust MMT compatibility + Server Map auto-optimization layer** accepting **both `.jar` bytecode and `.java` source mods**, capable of dropping directly into any existing modpack folder (`1.7.10`–`26.x`) where **MC Hyper trumps existing performance mods** (keeping all `12/12` MC Hyper optimizers active while structurally suppressing overlapping perf Mixins and preserving mod IDs/dependencies).

### Completed Phases (56/56 parallel `$0` Ember worktrees, 0 conflicts, 0 stubs)
- [x] **Phase 0–12:** Full 8-crate pure-Rust zero-JVM workspace + Perpetual Toolshed, `968,420` ATM10 methods lifted (`>99.9%`, `263/263` Server Map ceiling), **>2.5M real mod methods lifted across 6 eras (`1.12.2`–`26.2`) at `99.98%–100%` with zero panics**, universal Anvil chunk decoding across **7 real worlds (`1.15`, `1.16`, `1.18`, `1.21`, `26.1`, `26.3`, `Forge 1.20.1`, `0` failures)** + `1.7.10`/`1.12.2` pre-flattening `Blocks`/`Data`/`Add` 12-bit nibbles, ALL **12/12** structural optimization families (`F1–F12`), Java stdlib + `Level`/`BlockEntity`/`IItemHandler` capability C-ABI thunks (`501..=532`), Bukkit/Spigot/Paper/Bungee/Velocity plugin bridge, 2027 Dynamic Connectivity Islands (`16` hooked-up bases / `3,200` pipes / `32,768` slots in **`1.17 ms` p50**, `0` dupes, `parity=EXACT`), and non-destructive `--doctor` / `--serve --pack`.
- [x] **Phase 13 Wave 13A (`mchyper-mmt` + `mchyper-server`):** **MC Hyper Trumps Precedence Engine + Mixin Perf-Patch Suppressor** (`PrecedencePolicy::McHyperTrumps` default). All **`12/12`** MC Hyper optimizers ALWAYS stay ON while overlapping perf Mixins are structurally suppressed BEFORE conflict resolution (preserving mod IDs, dependencies, and gameplay Mixins). Proven live on **ATM10 8.7** (`active_families=12/12`, `superseded=292`, `suppressed_mixins=874`, `yielded=0`, `mod_identities_preserved=468`, `588 ms`) and **RLCraft 2.9.3** (`active_families=12/12`, `superseded=19`, `suppressed_mixins=120`, `yielded=0`, `mod_identities_preserved=180`, `136 ms`).
- [x] **Phase 13 Wave 13B (`mchyper-aot`):** **Native x86-64 Pipe Execution + Multi-Jar ATM10 `.o` AOT.** Compiled `528 B` of genuine Cranelift machine code executing a 500-tick item-pipe transfer over `Level` + `IItemHandler` + `HashSet` C-ABI hooks (`1,000` items moved, exact per-tick conservation, bit-identical to interpreter slot-for-slot, zero JVM) + compiled **6 real ATM10 jars (`2,554` methods, `1.38 MB` valid ELF `.o`)** with **`6/6` cache hits in `0 ms` warm reload**.
- [x] **Phase 13 Wave 13C (`mchyper-proto`):** **Real Unmodified 1.21.1 Desktop Client Join Wire Completeness** — added all 9 missing Play packets (`GameEventS2C(13)`, `ChunkBatchStart/Finished/Received`, `ConfirmTeleportation`, `SetDefaultSpawnPosition`, `SetHeldItem`, `PlayKeepAliveS2C/C2S`) + all **11 mandatory 1.21.1 Configuration registries (`27` validated anonymous NBT entries)**.
- [x] **Phase 13 Wave 13D (`tools/pack-matrix.ts`):** Smart nested-pack discovery (`--min-jars`, `--filter`, `--sort-by-jars`, parent-derived labels) + `superseded=` matrix parsing (`29/29` TS tests green, zero hardcoded mod/game names).

### Next Real-World Frontier (Phase 14+ Live Unmodified Desktop Client Join & Real 4-Base Stock ATM10 Comparison)
- **Wire Real 1.21.1 Desktop Client Join Flow (`mchyper-server`):** Upgrade `VanillaSessionServer` to send all 11 `full_vanilla_1_21_1_registries()`, `GameEvent(StartWaitingForLevelChunks=13)`, `SetDefaultSpawnPosition`, `ChunkBatchStart` -> compressed chunks -> `ChunkBatchFinished`, `SetHeldItem`, periodic `PlayKeepAlive`, and handle `ConfirmTeleportation` + `ChunkBatchReceived` + `PlayKeepAliveC2S` so an unmodified desktop Minecraft 1.21.1 client connects, loads terrain, walks, builds, and chats live!
- **Real 4-Base Stock ATM10 Meltdown vs. MC Hyper Receipt:** Execute `tools/base/multi-base.ts` on real Stock ATM10 8.7 via `compute` on `dev-box` for an official side-by-side 4-base receipt.
- **Full Pack AOT Compilation & Live Plugin Runtime Wiring (`mchyper-server`, `mchyper-mmt`, `mchyper-aot`):** Wire `PluginRegistry` (`plugins/*.jar`) + `AotDiskCache` compilation of real `mods/*.jar` directly into `--serve --pack` startup!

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
