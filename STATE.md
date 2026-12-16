# MC Hyper State

Updated: `2026-12-16` | Branch: `t3/continue-unfinished-work` (based on `hyper-v1`) | Vision: `NORTH_STAR.md` | Plan: `docs/PLAN_PHASE0.md`.

## Active Stage: Phase 18 Complete (`76/76` Straight Worktree Wins) — Production `--save-world` CoW Flushing (37 ms on Real ATM10), Pure-Rust `playerdata`, Multiplayer Entity Wire & ATM10 AT/AW Parser

Jon locked the full project vision on `2026-12-15`: **100% pure-Rust, zero-JVM Minecraft server rewritten for mods (10× faster)** with a **Rust MMT compatibility + Server Map auto-optimization layer** accepting **both `.jar` bytecode and `.java` source mods**, capable of dropping directly into any existing modpack folder (`1.7.10`–`26.x`) where **MC Hyper trumps existing performance mods** (keeping all `12/12` MC Hyper optimizers active while structurally suppressing overlapping perf Mixins and preserving mod IDs/dependencies).

### Completed Phases (76/76 parallel worktrees, 0 conflicts, 0 stubs)
- [x] **Phase 0–17:** Full 8-crate pure-Rust zero-JVM workspace + Perpetual Toolshed + `README.md` checked Capability Map, **>2.5M real mod methods lifted across 6 eras (`1.12.2`–`26.2`) at `99.98%–100%`**, universal Anvil chunk + `level.dat` decoding across **all 22 real worlds (`1.15`–`26.3`, `0` failures)** + multi-dimension parallel ticking, ALL **12/12** structural optimization families (`F1–F12`), **MC Hyper Trumps** proven across **16 real multi-era modpacks** (`12/12` ON on every pack, `874` ATM10 & `120` RLCraft perf Mixins suppressed while preserving all `468`/`180` mod identities), parallel 24-jar ATM10 `.o` AOT (`18,142` methods, `11.36 MB` native ELF `.o`, `13 ms` warm reload), ATM10 `MCHREG01` content cache (**cold `1.38 s` -> warm `113 ms`** for `52,467` blocks / `73,025` items / `80,328` recipes / `11,607` tags / `26` dims), live NeoForge (`16 ms`) & Fabric (`17 ms`) TCP probes, live conservation container GUI + `NativeModExecutor`, Bukkit/Spigot/Paper/Bungee/Velocity plugin bridge, and 2027 Dynamic Connectivity Islands (`16` hooked-up bases / `3,200` pipes / `32,768` slots in **`1.12 ms` p50**, `0` dupes, `parity=EXACT`).
- [x] **Phase 18 Wave 18A (`mchyper-server`):** Opt-in production `--save-world` atomic CoW `.mca` flusher (`/save-all` + clean shutdown, default stays 100% read-only) + warm `MCHREG01` content-registry cache wired into `--serve --pack` (live ATM10 NeoForge probe querying `/recipes minecraft:stone` passed in **`17 ms`**) + `chaos_bench.rs` clippy 1.100 hygiene (`32/32` server tests green).
- [x] **Phase 18 Wave 18B (`mchyper-world`):** Pure-Rust `playerdata/<uuid>.dat` GZip NBT codec (`PlayerSave`, modern 1.21 `components` + legacy 1.12 `Count: Byte`/`Dimension: Int`, surgical atomic CoW save preserving `neoforge:attachments` & `ForgeData` bit-identically with `unexpected_diffs=0`) + real ATM10 CoW `.mca` proof on `dev-box`: **`r.0.0.mca` (`3` modified + `1,021` untouched chunks, `5` mutated blocks) flushed in `37 ms` with `unexpected_diffs=0`**!
- [x] **Phase 18 Wave 18C (`mchyper-proto`):** All 13 Minecraft 1.21.1 (protocol 767) multiplayer visibility, movement, chat, and survival wire codecs (`PlayerInfoUpdate/Remove`, `SpawnEntity`, `TeleportEntity`, `RemoveEntities`, `SetPlayerPosition/Rotation`, `SetHeldItem`, `ChatMessage`, `SetHealth`, `SetExperience`, `UpdateTime`, `46/46` proto tests green).
- [x] **Phase 18 Wave 18D (`mchyper-mmt`):** Pure-Rust Forge/NeoForge Access Transformer (`accesstransformer.cfg`) & Fabric Access Widener (`*.accesswidener`) parser + monotonic merger — proven live on **ATM10 8.7 (`468` jars: `233` AT + `27` AW files -> `4,838` raw / `3,045` merged rules across `1,073` classes in `290 ms`)** and **Fabric 1.21.1 (`150` jars: `7` AT + `75` AW -> `1,859` merged rules in `577 ms`)**.

### Next Real-World Frontier (Phase 19+ Live Multiplayer Survival + PlayerData + FE/Fluid/Redstone Capabilities + 64-Jar AOT Symbol Manifest)
- **Live Multiplayer Visibility + `playerdata` Persistence (`mchyper-server`):** Wire Tab-list, `SpawnEntity`, live `TeleportEntity` movement broadcast, public chat, health/XP/time, and `playerdata/<uuid>.dat` load/save directly into `VanillaSessionServer`.
- **Unified Pack Config/KubeJS & AT/AW Doctor (`mchyper-mmt`):** Complete structural pack diagnostics including `config/`, `kubejs/server_scripts/`, AT/AW rules, and content registry stats.
- **FE/RF Power (`IEnergyStorage`), Fluid (`IFluidHandler`) & Redstone Dirty-Wake C-ABI Thunks (`mchyper-jvmrt`):** Complete the NeoForge/Forge/Fabric modded capability trifecta (Items + Power + Fluids + Redstone) with strict conservation!
- **O(1) Native AOT Symbol Manifest (`mchyper-aot`):** Fast indexed lookup over 64+ real parallel-compiled ATM10 jars (`>40,000` methods) with `<50 ms` warm reload.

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
