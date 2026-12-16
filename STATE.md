# MC Hyper State

Updated: `2026-12-16` | Branch: `t3/continue-unfinished-work` (based on `hyper-v1`) | Vision: `NORTH_STAR.md` | Plan: `docs/PLAN_PHASE0.md`.

## Active Stage: Phase 12 Complete (`52/52` `$0` Ember Wins) — Universal Multi-Era Saves (`1.7.10`–`26.3`), Capability Thunks, Plugin Bridge & Drop-In Runtime

Jon locked the full project vision on `2026-12-15`: **100% pure-Rust, zero-JVM Minecraft server rewritten for mods (10× faster)** with a **Rust MMT compatibility + Server Map auto-optimization layer** accepting **both `.jar` bytecode and `.java` source mods**, capable of dropping directly into any existing modpack folder (`1.7.10`–`26.x`) where **MC Hyper trumps existing performance mods** (keeping all 12/12 MC Hyper optimizers active while structurally suppressing overlapping perf Mixins and preserving mod IDs/dependencies).

### Completed Phases (52/52 parallel `$0` Ember worktrees, 0 conflicts, 0 stubs)
- [x] **Phase 0–11:** Full 8-crate pure-Rust zero-JVM workspace + Perpetual Toolshed, `968,420` ATM10 methods lifted (`>99.9%`, `263/263` Server Map ceiling), **>2.5M real mod methods lifted across 6 eras (`1.12.2`–`26.2`) at `99.98%–100%` with zero panics**, `28.5 MB` 12-family Pack IR Cache (`7.3 ms` census), ALL **12/12** structural optimization families (`F1–F12`), `2,663` real ATM10 Pipez + Functional Storage methods compiled natively + ELF/COFF `.o` AOT disk cache (`0 ms` warm reloads), first-class `.java` source parity, 9 protocol eras (`1.7.10`–`26.1`) + mod/plugin channel codecs, 2027 Dynamic Connectivity Islands (`16` hooked-up bases / `3,200` pipes / `32,768` slots in **`1.17 ms` p50**, `0` dupes, `parity=EXACT`), and non-destructive `--doctor` / `--serve --pack`.
- [x] **Phase 12 Wave 12A (`mchyper-world`):** Universal multi-era Anvil chunk decoder (`1.7.10`–`26.3`): pre-flattening `Blocks`/`Data`/`Add` 12-bit nibbles (modded ID `3077` round-trip verified), `1.13`–`1.15` stretched spanning bit-unpack, `1.16`–`1.17` padded `Level.Sections`, and `1.18`–`26.3` modern (including `26.3` string palette entries). Proven live on **7 real worlds (`1.15`, `1.16`, `1.18`, `1.21`, `26.1`, `26.3`, `Forge 1.20.1`) with `0` failures**.
- [x] **Phase 12 Wave 12B (`mchyper-server`):** Unified drop-in pack runtime (`VanillaSessionConfig` inheriting `server.properties` MOTD/max-players/compression, external `.runs/aot-cache` boundary, `--doctor` structural coexistence output, load-flake timeout hardening, byte-identical non-destructive pack E2E).
- [x] **Phase 12 Wave 12C (`mchyper-jvmrt`):** Java stdlib (`String` exact Java `hashCode()`/`concat`/`contains`/`equals` + `HashSet`, hooks `501..=515`) + real `Level` block & simulate-safe `IItemHandler` capability C-ABI thunks (`520..=532`). Proven via 500-step pure C-ABI pipe transfer moving `1,000` items with `src + dst == 1000` every step (`dupes=0, losses=0`).
- [x] **Phase 12 Wave 12D (`mchyper-mmt`, `tools/`):** Pure-Rust Bukkit/Spigot/Paper/Bungee/Velocity plugin bridge (`plugin.yml`, `paper-plugin.yml`, `bungee.yml`, `velocity-plugin.json`, fail-closed topological dependency order, unified `EventBus` & command dispatch) + generic multi-pack compatibility matrix auditor (`tools/pack-matrix.ts`).

### Next Real-World Frontier (Phase 13+ MC Hyper Trumps, Native Capability Execution & Real Desktop Client Join)
- **MC Hyper Trumps (`mchyper-mmt`):** Flip coexistence precedence so all `12/12` MC Hyper optimizers ALWAYS stay ON while overlapping external perf Mixins are structurally suppressed (keeping mod IDs, dependencies, and gameplay Mixins intact).
- **Native Cranelift Pipe & Multi-Jar `.o` AOT (`mchyper-aot`):** Compile & execute native x86-64 pipe ticks directly against the `501..=532` stdlib + `IItemHandler` C-ABI hooks and compile top ATM10 jars into warm-cached `.o` objects.
- **Real Unmodified 1.21.1 Client Join (`mchyper-proto`, `mchyper-server`):** Complete exact 1.21.1 Configuration registries, `GameEvent(StartWaitingForLevelChunks)`, `ChunkBatchStart/Finished`, `SetDefaultSpawnPosition`, and `KeepAlive` loop so a real desktop Minecraft client joins and plays live.
- **4-Base Stock ATM10 Meltdown vs. MC Hyper Receipt:** Run `tools/base/multi-base.ts` on real Stock ATM10 8.7 on `dev-box` for side-by-side real-world receipts.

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
