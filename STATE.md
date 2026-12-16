# MC Hyper State

Updated: `2026-12-16` | Branch: `t3/continue-unfinished-work` (based on `hyper-v1`) | Vision: `NORTH_STAR.md` | Plan: `docs/PLAN_PHASE0.md`.

## Active Stage: Phase 16 Complete (`68/68` `$0` Ember Wins) — Full Modded Content Extraction (ATM10 52k Blocks / 73k Items / 80k Recipes), Modded Sync & GUI Wire, Native Mod Executor & Real Spawn Streaming

Jon locked the full project vision on `2026-12-15`: **100% pure-Rust, zero-JVM Minecraft server rewritten for mods (10× faster)** with a **Rust MMT compatibility + Server Map auto-optimization layer** accepting **both `.jar` bytecode and `.java` source mods**, capable of dropping directly into any existing modpack folder (`1.7.10`–`26.x`) where **MC Hyper trumps existing performance mods** (keeping all `12/12` MC Hyper optimizers active while structurally suppressing overlapping perf Mixins and preserving mod IDs/dependencies).

### Completed Phases (68/68 parallel `$0` Ember worktrees, 0 conflicts, 0 stubs)
- [x] **Phase 0–15:** Full 8-crate pure-Rust zero-JVM workspace + Perpetual Toolshed + `README.md` checked Capability Map, **>2.5M real mod methods lifted across 6 eras (`1.12.2`–`26.2`) at `99.98%–100%`**, universal Anvil chunk + `level.dat` decoding across **all 22 real worlds (`1.15`–`26.3`, `0` failures)** + multi-dimension parallel ticking, ALL **12/12** structural optimization families (`F1–F12`), **MC Hyper Trumps** proven across **16 real multi-era modpacks** (`12/12` ON on every pack, `874` ATM10 & `120` RLCraft perf Mixins suppressed while preserving all `468`/`180` mod identities), parallel 24-jar ATM10 `.o` AOT (`18,142` methods, `11.36 MB` native ELF `.o`, `13 ms` warm reload), live drop-in ATM10 + real 15,876-chunk world + 4 concurrent 1.21.1 TCP clients (`19 ms` total, `8/8` warm AOT hits), Bukkit/Spigot/Paper/Bungee/Velocity plugin bridge, and 2027 Dynamic Connectivity Islands (`16` hooked-up bases / `3,200` pipes / `32,768` slots in **`1.12 ms` p50**, `0` dupes, `parity=EXACT`).
- [x] **Phase 16 Wave 16A (`mchyper-mmt`):** Universal zero-JVM Modded Content Registry Extractor (`content_registry.rs`) + O(1) F11 `RecipeIndex` — extracted **ATM10 8.7 (`469` jars in `5.68 s`): `52,467` blocks, `73,025` items, `80,328` recipes (`<1 ms` lookup), `11,607` tags, `26` custom dimensions, `44,798` loot tables** and **RLCraft 2.9.3 (`180` Forge 1.12.2 jars in `0.45 s`): `1,310` blocks, `4,094` items, `2,081` recipes** with zero hardcoded mod names!
- [x] **Phase 16 Wave 16B (`mchyper-proto`):** NeoForge/Fabric/Forge modded registry sync payloads (`ModdedRegistrySyncPayload`, 600-entry round-trips), 1.21.1 container/machine GUI packets (`OpenScreenS2C 0x33`, `ContainerSetSlotS2C 0x15`, `ClickContainerC2S 0x0E`, `CloseContainerC2S 0x0F`), and `UpdateRecipesS2C 0x77` (1,000-recipe round-trip, `40/40` proto tests green).
- [x] **Phase 16 Wave 16C (`mchyper-aot`):** Live `NativeModExecutor` compiling `.java` + `.class`/`.jar` tick handlers to x86-64 machine code bound to `McRuntime` (`1..=532`) while enforcing **MC Hyper Trumps** before compilation — 200-tick dual-mod pipeline (`Chest A -> Pipe -> Buffer B -> Machine -> Drawer C`, `400` items conserved every tick, suppressed perf mixin `0` bytes, bit-identical to interpreter) + safe real ATM10 jar loading with zero panics.
- [x] **Phase 16 Wave 16D (`mchyper-server`):** Real `level.dat` spawn coords & spawn-centered `.mca` chunk streaming (proven on real ATM10 save at `(-32, 67, 0)` with `25` chunks) + multi-core parallel pack AOT respecting MC Hyper Trumps + stabilized `server_e2e` load-time cap.

### Next Real-World Frontier (Phase 17+ Live Modded Play, Safe CoW Save Flushing & Persistent Content Cache)
- **Live Modded Sync + Interactive Container GUI + Native Tick Bridge (`mchyper-server`):** Wire `PackContentRegistry` -> `ModdedRegistrySyncPayload` + `UpdateRecipesS2C` + `/recipes <item>`, conservation-checked `OpenScreen`/`ClickContainer` chest/drawer GUI, and `NativeModExecutor` inside `--serve --pack`.
- **Persistent Pack Content Registry Cache (`mchyper-mmt`):** Instant `<150 ms` warm disk reload of ATM10's `52,467` blocks / `73,025` items / `80,328` recipes.
- **Safe Copy-On-Write `.mca` Save Flusher (`mchyper-world`):** Atomic block-mutation persistence into real modded `.mca` regions preserving every untouched chunk and modded `block_entities` / `entities` NBT tag bit-for-bit.
- **Modded-Client Probe (`tools/client-probe.ts`):** Verify `neoforge` / `fabric` channel negotiation & live `/recipes` + scaling summary in `tools/bench-rust.ts`.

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
