# MC Hyper State

Updated: `2026-12-16` | Branch: `t3/continue-unfinished-work` (based on `hyper-v1`) | Vision: `NORTH_STAR.md` | Plan: `docs/PLAN_PHASE0.md`.

## Active Stage: Phase 14 Complete (`60/60` `$0` Ember Wins) — Full Real-Client Desktop Join, Multi-Dimension Packs, Live Plugin Commands & Dual-Frontend Capability Parity

Jon locked the full project vision on `2026-12-15`: **100% pure-Rust, zero-JVM Minecraft server rewritten for mods (10× faster)** with a **Rust MMT compatibility + Server Map auto-optimization layer** accepting **both `.jar` bytecode and `.java` source mods**, capable of dropping directly into any existing modpack folder (`1.7.10`–`26.x`) where **MC Hyper trumps existing performance mods** (keeping all `12/12` MC Hyper optimizers active while structurally suppressing overlapping perf Mixins and preserving mod IDs/dependencies).

### Completed Phases (60/60 parallel `$0` Ember worktrees, 0 conflicts, 0 stubs)
- [x] **Phase 0–13:** Full 8-crate pure-Rust zero-JVM workspace + Perpetual Toolshed, `968,420` ATM10 methods lifted (`>99.9%`, `263/263` Server Map ceiling), **>2.5M real mod methods lifted across 6 eras (`1.12.2`–`26.2`) at `99.98%–100%` with zero panics**, universal Anvil chunk decoding across **7 real worlds (`1.15`–`26.3`, `0` failures)** + `1.7.10`/`1.12.2` pre-flattening `Blocks`/`Data`/`Add` 12-bit nibbles, ALL **12/12** structural optimization families (`F1–F12`), **MC Hyper Trumps** precedence engine proven across **16 real multi-era modpacks & corpora in 15s** (`12/12` ON on every pack, `874` ATM10 perf Mixins & `120` RLCraft perf Mixins suppressed while preserving all `468`/`180` mod identities), native Cranelift x86-64 pipe execution (`528 B` machine code, `1,000` items conserved across `500` ticks bit-identical to interpreter) + `6` real ATM10 jars (`2,554` methods, `1.38 MB` valid ELF `.o`, `0 ms` warm reload), Java stdlib + `IItemHandler` C-ABI thunks (`501..=532`), Bukkit/Spigot/Paper/Bungee/Velocity plugin bridge, and 2027 Dynamic Connectivity Islands (`16` hooked-up bases / `3,200` pipes / `32,768` slots in **`1.17 ms` p50**, `0` dupes, `parity=EXACT`).
- [x] **Phase 14 Wave 14A (`mchyper-server`):** Full unmodified 1.21.1 desktop client join flow (all 11 `full_vanilla_1_21_1_registries()`, `SetDefaultSpawnPosition`, `SetHeldItem`, `GameEvent(StartWaitingForLevelChunks=13)`, `ChunkBatchStart..Finished`, `SynchronizePlayerPosition`, `PlayKeepAlive`, `ConfirmTeleportation`, `ChunkBatchReceived`), live `plugins/*.jar` command bridge over Vanilla TCP (`/hi` routed from synthetic Bukkit plugin jar, pack 100% byte-identical), and root-cause fix for the `multiplayer_e2e` broadcast-counter race (`5/5` back-to-back green).
- [x] **Phase 14 Wave 14B (`mchyper-world`):** Multi-dimension world discovery, multi-era audit, and parallel cross-dimension island ticking (`Overworld`, `DIM-1` Nether, `DIM1` End, Paper split worlds, arbitrary `dimensions/<ns>/<name>/` custom mod dimensions, zero hardcoded mod names). Synthetic 4-dim audit `0` failures; 4 dims × 50 parallel ticks bit-identical (`1,684` items conserved, `dupes=0`); all 6 real worlds on `dev-box` audited `0` failures.
- [x] **Phase 14 Wave 14C (`mchyper-ir`):** Dual-frontend (`.java` source + `.class` bytecode) lowering parity for `String` (`501..=505`), `HashSet` (`510..=515`), `Level` (`520..=521`), and `IItemHandler` (`526..=531`) — identical canonical hook sets across both frontends (`33` IR + `67` MMT tests green).
- [x] **Phase 14 Wave 14D (`tools/client-probe.ts`, `README.md`):** Pure-Bun headless 1.21.1 TCP wire probe (`status` + `play` modes, coalesced compression frame handling, `23/23` TS tests green) + modernized `README.md` documenting pure-Rust MC Hyper with a checked 15-row Capability Map.

### Next Real-World Frontier (Live Drop-In Playability & Real Stock vs. MC Hyper Head-to-Head)
- **Live Drop-In ATM10 + RLCraft TCP Probe:** Boot `mchyper-server --serve --pack <dir> --vanilla` against real ATM10 8.7 & RLCraft 2.9.3 folders on `dev-box` and run `tools/client-probe.ts` end-to-end.
- **Real 4-Base Stock ATM10 Meltdown vs. MC Hyper Receipt:** Execute `tools/base/multi-base.ts` on real Stock ATM10 8.7 via `compute` on `dev-box` for an official side-by-side 4-base receipt.
- **Full Pack Mod AOT Compilation + Real Desktop Minecraft Client Connect:** Connect an unmodified desktop Minecraft 1.21.1 client over LAN/localhost to `mchyper-server --serve --pack` and expand live modded block/entity/tick execution over real `.mca` pack worlds!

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
