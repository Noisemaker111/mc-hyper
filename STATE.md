# MC Hyper State

Updated: `2026-12-16` | Branch: `t3/continue-unfinished-work` (based on `hyper-v1`) | Vision: `NORTH_STAR.md` | Plan: `docs/PLAN_PHASE0.md`.

## Active Stage: Phase 21 Complete (`88/88` Straight Worktree Wins) — Real ATM10 BlockEntity Audit (62 ms), Live KubeJS Server Patching, 1.21.1 Interaction Wire & Fast-Cold Policy

Jon locked the full project vision on `2026-12-15`: **100% pure-Rust, zero-JVM Minecraft server rewritten for mods (10× faster)** with a **Rust MMT compatibility + Server Map auto-optimization layer** accepting **both `.jar` bytecode and `.java` source mods**, capable of dropping directly into any existing modpack folder (`1.7.10`–`26.x`) where **MC Hyper trumps existing performance mods** (keeping all `12/12` MC Hyper optimizers active while structurally suppressing overlapping perf Mixins and preserving mod IDs/dependencies).

### Completed Phases (88/88 parallel worktrees, 0 conflicts, 0 stubs)
- [x] **Phase 0–20:** Full 8-crate pure-Rust zero-JVM workspace + Perpetual Toolshed + `README.md` checked Capability Map, **>2.5M real mod methods lifted across 6 eras (`1.12.2`–`26.2`) at `99.98%–100%`**, universal Anvil chunk + `level.dat` + `playerdata` decoding across **all 22 real worlds (`1.15`–`26.3`, `0` failures)** + multi-dimension parallel ticking + **37 ms surgical CoW `.mca` flush on real ATM10 `r.0.0.mca` (`1,021` untouched chunks, `unexpected_diffs=0`)**, ALL **12/12** structural optimization families (`F1–F12`), **MC Hyper Trumps** proven across **16 real multi-era modpacks** (`12/12` ON on every pack, `874` ATM10 & `120` RLCraft perf Mixins suppressed while preserving all `468`/`180` mod identities), **ALL `468` REAL ATM10 JARS compiled to `934,800–934,979` native ELF `.o` symbols (`602–641 MB`, `1.57–1.72 s` warm reload, `468/468` hits)**, ATM10 `MCHREG01` content cache (**cold `1.38 s` -> warm `113 ms`** for `52,467` blocks / `73,025` items / `80,328` recipes / `11,607` tags / `26` dims), all `204` ATM10 KubeJS server scripts patched in **`119 ms`**, real ATM10 AT/AW scan (`3,045` merged rules in `290 ms`), native x86-64 350-tick FE/Fluid/Redstone/Item machine (`parity=100%`, `dupes=0`), live multiplayer survival & `playerdata` persistence, Bukkit/Spigot/Paper/Bungee/Velocity plugin bridge, and 2027 Dynamic Connectivity Islands (`16` hooked-up bases / `3,200` pipes / `32,768` slots in **`1.12 ms` p50**, `0` dupes, `parity=EXACT`).
- [x] **Phase 21 Wave 21A (`mchyper-aot`):** Largest-jar-first parallel scheduling + `ColdCompilePolicy` giant-method guard (`184` oversized ATM10 methods guarded, `.o` footprint trimmed `641 MB` -> `602 MB`, warm reload `1,721 ms` -> **`1,570 ms`** across all `468/468` ATM10 jars; cold `1,131 s` exposed remaining per-jar/object-emit bottleneck targeted in Phase 22A).
- [x] **Phase 21 Wave 21B (`mchyper-server`):** Live KubeJS recipe patcher wired into `--serve --pack` (`kubejs_live_recipes_e2e` proves `event.remove` + `event.shaped` take effect live in `UpdateRecipesS2C` & `/recipes` over NeoForge TCP) + CLI path trimming (`--doctor` verified live on ATM10 `829 ms` and RLCraft `246 ms`).
- [x] **Phase 21 Wave 21C (`mchyper-world`):** Pure-Rust `BlockEntityStore` NBT hydrator (`block_entities` + legacy `1.12.2` `Level.TileEntities`) & surgical CoW flusher (`Items`, `Energy`, `Fluid`, `unexpected_diffs=0`) — audited `512` real ATM10 chunks (`105` block entities, `20` unique types) in **`62 ms`**.
- [x] **Phase 21 Wave 21D (`mchyper-proto`):** 7 Minecraft 1.21.1 world interaction & full inventory wire codecs (`BlockEntityDataS2C 0x07`, `ContainerSetContentS2C 0x13`, `SetEquipmentS2C 0x5B`, `SwingArmC2S 0x36`, `PlayerCommandC2S 0x25`, `InteractEntityC2S 0x16`, `SetCreativeModeSlotC2S 0x32`, `11/11` new tests green).

### Next Real-World Frontier (Phase 22+ Crush 468-Jar Cold Compile Bottleneck, Live BlockEntity CoW Chests, Built-In Zero-JVM Profiler & Updated Docs)
- **Profile & Crush 468-Jar Cold AOT (`mchyper-aot`):** Find and eliminate the exact O(N²) / per-method allocation bottleneck inside `object_aot.rs` so compiling all 468 ATM10 jars drops from `18.8 min` to `< 2 min` cold while keeping `< 1.6 s` warm!
- **Live BlockEntity CoW Chests & World Interactions (`mchyper-server`):** Wire `BlockEntityStore` + `flush_block_entities_cow` + `interaction_1_21_1` packets into `VanillaSessionServer`.
- **Built-In Zero-JVM Server Profiler (`mchyper-core`):** Native Spark-equivalent rolling TPS/MSPT (`p50`/`p95`/`p99`) + per-chunk/base hot-spot telemetry with `<1 µs` overhead.
- **Interactive Probe & Modernized README (`tools/client-probe.ts`, `README.md`):** Add live movement/swing/chest probe flags and update `README.md` with verified Phase 15–21 receipts and drop-in quick-start.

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
