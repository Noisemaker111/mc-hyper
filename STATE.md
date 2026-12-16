# MC Hyper State

Updated: `2026-12-16` | Branch: `t3/continue-unfinished-work` (based on `hyper-v1`) | Vision: `NORTH_STAR.md` | Plan: `docs/PLAN_PHASE0.md`.

## Active Stage: Phase 22 Complete (`92/92` Straight Worktree Wins) — Live BlockEntity CoW Chests, 18.6 ns Zero-JVM Profiler, 21 ms Live Interactive ATM10 Probe & Exact 120× Cold-AOT Root Cause Found

Jon locked the full project vision on `2026-12-15`: **100% pure-Rust, zero-JVM Minecraft server rewritten for mods (10× faster)** with a **Rust MMT compatibility + Server Map auto-optimization layer** accepting **both `.jar` bytecode and `.java` source mods**, capable of dropping directly into any existing modpack folder (`1.7.10`–`26.x`) where **MC Hyper trumps existing performance mods** (keeping all `12/12` MC Hyper optimizers active while structurally suppressing overlapping perf Mixins and preserving mod IDs/dependencies).

### Completed Phases (92/92 parallel worktrees, 0 conflicts, 0 stubs)
- [x] **Phase 0–21:** Full 8-crate pure-Rust zero-JVM workspace + Perpetual Toolshed + `README.md` checked Capability Map, **>2.5M real mod methods lifted across 6 eras (`1.12.2`–`26.2`) at `99.98%–100%`**, universal Anvil chunk + `level.dat` + `playerdata` + `BlockEntity` decoding across **all 22 real worlds (`1.15`–`26.3`, `0` failures)** + multi-dimension parallel ticking + **37 ms surgical CoW `.mca` flush (`unexpected_diffs=0`)** + **62 ms real ATM10 BlockEntity audit**, ALL **12/12** structural optimization families (`F1–F12`), **MC Hyper Trumps** proven across **16 real multi-era modpacks** (`12/12` ON on every pack, `874` ATM10 & `120` RLCraft perf Mixins suppressed while preserving all `468`/`180` mod identities), **ALL `468` REAL ATM10 JARS compiled to `934,800` native ELF `.o` symbols (`602 MB`, `1.57–1.71 s` warm reload, `468/468` hits)**, ATM10 `MCHREG01` content cache (**cold `1.38 s` -> warm `113 ms`** for `52,467` blocks / `73,025` items / `80,328` recipes / `11,607` tags / `26` dims), all `204` ATM10 KubeJS scripts patched live in **`119 ms`**, real ATM10 AT/AW scan (`3,045` merged rules in `290 ms`), native x86-64 350-tick FE/Fluid/Redstone/Item machine (`parity=100%`, `dupes=0`), live multiplayer survival & `playerdata` persistence, Bukkit/Spigot/Paper/Bungee/Velocity plugin bridge, and 2027 Dynamic Connectivity Islands (`16` hooked-up bases / `3,200` pipes / `32,768` slots in **`1.12 ms` p50**, `0` dupes, `parity=EXACT`).
- [x] **Phase 22 Wave 22A (`mchyper-aot`):** Eliminated per-method `TargetIsa`/`Context`/`FunctionBuilderContext` reallocs & block-local SSA `Variable` blowup (`stress_200_1200`: **`15 ms`** release; `throughput_5k`: **`238 ms`** release, `5 ms` emit) AND per-jar telemetry exposed the exact `120×` cold bottleneck: `ScalableCatsForce` spent only `7.37 s` in `lift+codegen+emit` vs. `896.5 s` wall because `define_function` failures restarted the entire jar from method 0! (Targeted in Phase 23A for `< 60 s` full 468-jar cold compile!)
- [x] **Phase 22 Wave 22B (`mchyper-server`):** Live `.mca` BlockEntity chest hydration + surgical CoW persistence (`world_interaction_be_e2e`: right-clicking hydrated chest opens real `Items` via `OpenScreen`+`ContainerSetContent`+`BlockEntityData`, moves `32` items with `dupes=0`, flushes via `flush_block_entities_cow` preserving `UpgradeModules` & untouched chunks with `unexpected_diffs=0`) + live `SwingArm`/`PlayerCommand`/`InteractEntity`/`SetCreativeModeSlot` handling.
- [x] **Phase 22 Wave 22C (`mchyper-core`):** Zero-alloc fixed-capacity ring-buffer `TickTelemetry` server profiler & per-chunk hot-spot leaderboard (`0.0186 µs/tick` = **`18.6 ns/tick`** overhead, exact TPS & `p50`/`p95`/`p99`/`max` MSPT).
- [x] **Phase 22 Wave 22D (`tools/client-probe.ts`, `README.md`):** Added `--test-move` & `--test-chest` probes (proven live against real ATM10 8.7: **2 concurrent NeoForge clients `move_ok=true chest_ok=true cmd_reply=OK` in `21 ms`**) + updated `README.md` with verified receipts and 4-command drop-in quick-start.

### Next Real-World Frontier (Phase 23+ 45× Faster Cold 468-Jar AOT, Live `/tps` & `/profiler`, Transactional Save Coordinator & Universal Auto-Map)
- **Zero-Restart `ctx.compile()`-Before-Declare (`mchyper-aot`):** Eliminate jar restarts on failing methods to crush all-468-jar ATM10 cold compile from `909 s` (15 min) down to `< 60 s` — faster than Stock Java ATM10 boots once (`151–166 s`)!
- **Live `/tps` & `/profiler` (`mchyper-server`):** Wire `TickTelemetry` into live chat commands on `VanillaSessionServer`.
- **Transactional Multi-Dim Save Coordinator (`mchyper-world`):** Atomic CoW flush of chunks + BlockEntities + `playerdata` in one coordinated save pass.
- **Universal Pack Auto-Map (`mchyper-mmt`):** Auto-generate structural F1–F12 Server Map JSONL rows for ANY unseen modpack in seconds (zero hardcoded mod names).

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
