# MC Hyper State

Updated: `2026-12-16` | Branch: `t3/continue-unfinished-work` (based on `hyper-v1`) | Vision: `NORTH_STAR.md` | Plan: `docs/PLAN_PHASE0.md`.

## Active Stage: Phase 17 Complete (`72/72` Straight Worktree Wins) — Live Modded Registry/Recipe Sync, 113 ms Warm ATM10 Content Cache, Conservation GUI & Copy-On-Write Anvil Flusher

Jon locked the full project vision on `2026-12-15`: **100% pure-Rust, zero-JVM Minecraft server rewritten for mods (10× faster)** with a **Rust MMT compatibility + Server Map auto-optimization layer** accepting **both `.jar` bytecode and `.java` source mods**, capable of dropping directly into any existing modpack folder (`1.7.10`–`26.x`) where **MC Hyper trumps existing performance mods** (keeping all `12/12` MC Hyper optimizers active while structurally suppressing overlapping perf Mixins and preserving mod IDs/dependencies).

### Completed Phases (72/72 parallel worktrees, 0 conflicts, 0 stubs)
- [x] **Phase 0–16:** Full 8-crate pure-Rust zero-JVM workspace + Perpetual Toolshed + `README.md` checked Capability Map, **>2.5M real mod methods lifted across 6 eras (`1.12.2`–`26.2`) at `99.98%–100%`**, universal Anvil chunk + `level.dat` decoding across **all 22 real worlds (`1.15`–`26.3`, `0` failures)** + multi-dimension parallel ticking, ALL **12/12** structural optimization families (`F1–F12`), **MC Hyper Trumps** proven across **16 real multi-era modpacks** (`12/12` ON on every pack, `874` ATM10 & `120` RLCraft perf Mixins suppressed while preserving all `468`/`180` mod identities), parallel 24-jar ATM10 `.o` AOT (`18,142` methods, `11.36 MB` native ELF `.o`, `13 ms` warm reload), ATM10 full content extraction (`52,467` blocks / `73,025` items / `80,328` recipes / `11,607` tags / `26` dims / `44,798` loot tables), live `NativeModExecutor` dual-mod 200-tick pipeline (`400` items conserved, bit-identical), Bukkit/Spigot/Paper/Bungee/Velocity plugin bridge, and 2027 Dynamic Connectivity Islands (`16` hooked-up bases / `3,200` pipes / `32,768` slots in **`1.12 ms` p50**, `0` dupes, `parity=EXACT`).
- [x] **Phase 17 Wave 17A (`mchyper-server`):** Live modded registry sync (`ModdedRegistrySyncPayload`), bulk `UpdateRecipesS2C`, live `/recipes <item>` F11 lookup, conservation-checked 27-slot interactive container GUI (`/chest` -> `OpenScreen`/`SetSlot`/`ClickContainer`/`CloseContainer`, `dupes=0`), and `NativeModExecutor` + `McRuntime` wired into `DropInVanillaSession` (`28/28` server tests green).
- [x] **Phase 17 Wave 17B (`mchyper-mmt`):** Persistent content-addressed binary disk cache (`MCHREG01`) with SHA-256 pack metadata fingerprint & external-cache safety guard — proven live on **ATM10 8.7 (`469` jars) in release: cold `1,376 ms` -> warm `113 ms` (`23.22 MB` cache, exact equality across all `52,467` blocks / `73,025` items / `80,328` recipes / `11,607` tags / `26` dims)**!
- [x] **Phase 17 Wave 17C (`mchyper-world`):** Surgical Copy-On-Write Anvil `.mca` block-mutation save flusher (`chunk_save.rs`) — copies untouched chunks verbatim, patches ONLY targeted `sections[].block_states`, preserves every modded `block_entities` & `NeoForgeData` tag bit-identically (`unexpected_diffs=0`), writes atomically via temp + `sync_all` + rename.
- [x] **Phase 17 Wave 17D (`tools/client-probe.ts`, `tools/bench-rust.ts`):** Modded-client TCP protocol probe (`--loader vanilla|neoforge|fabric`) + `--with-scale` scaling table in `bench-rust.ts` (`49/49` TS tests green). Proven live against ATM10 drop-in server: **2 concurrent NeoForge clients `OK` in `16 ms`, 2 concurrent Fabric clients `OK` in `17 ms`** (`custom_payloads=1`, `11` registries, `25` chunks, `terrain_ready=true`, `keepalive_acked=true`).

### Next Real-World Frontier (Phase 18+ Production Save Flushing, PlayerData, Multiplayer Entity Visibility & Access Transformers)
- **Production `--save-world` + Warm Content Cache (`mchyper-server`):** Wire `load_or_extract_pack_content_registry` (`113 ms` warm ATM10!) + opt-in `--save-world` atomic CoW `.mca` flushing (`/save-all` & shutdown) directly into `--serve --pack`.
- **Real `playerdata/<uuid>.dat` Codec (`mchyper-world`):** Pure-Rust GZip NBT player save reader/writer preserving position, dimension, inventory, EnderChest, XP/health, and all custom modded player attachments bit-identically + real ATM10 `.mca` CoW path fix.
- **Multiplayer Entity & Survival Wire (`mchyper-proto`):** 1.21.1 `PlayerInfoUpdate/Remove`, `SpawnEntity`, `TeleportEntity`, `RemoveEntities`, movement, hotbar, chat, health, XP, and world time packets so multiple real desktop players see each other move and build live.
- **Access Transformer & Access Widener Parser (`mchyper-mmt`):** Structural parser for NeoForge/Forge `META-INF/accesstransformer.cfg` and Fabric `*.accesswidener` across all 468 ATM10 & Fabric pack jars with zero hardcoded mod names.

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
