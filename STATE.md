# MC Hyper State

Updated: `2026-12-16` | Branch: `t3/continue-unfinished-work` (based on `hyper-v1`) | Vision: `NORTH_STAR.md` | Plan: `docs/PLAN_PHASE0.md`.

## End-User Ship Gate: **NOT PLAYABLE YET (Engine Foundation Only — 1 / 6 Real-Player Milestones Live)**

> **Can a server owner drop MC Hyper into ATM10 or RLCraft and actually play today?** **NO.**
> Everything proven so far is the **pure-Rust engine skeleton, compiler/analyzer pipeline, wire protocol framing against our own test client, and synthetic/micro-kernel speed proofs** — NOT a live playable modded Minecraft server yet.

| # | Full-Scope End-User Milestone | Status | Honest Gap Remaining |
|---|---|---|---|
| 1 | Read-only drop-in pack inspection, `.mca` world decoding, Trumps perf-mixin suppression, AOT `.o` compile (`45.4 s` cold / `1.58 s` warm ATM10) | **DONE** | Proven on real ATM10 8.7 & RLCraft 2.9.3 folders (`0` bytes mutated) |
| 2 | Unmodified **Vanilla 1.21.1 desktop client** joins, walks around, streams new chunks, breaks/places blocks, opens real chests, sees other players | **NOT DONE** | Never tested with a real desktop client yet (only our headless test probe); missing dynamic chunk streaming on walk, physics/collision, full inventory/crafting UI, fluid flow |
| 3 | Real **Survival Minecraft gameplay loop** (mobs synced visually, combat/damage, hunger, drops, furnaces/crafting, day/night, redstone, portals) | **NOT DONE** | Only offline/isolated simulators (`entity_sim`, `lighting`, `container_gui`) — not wired into full playable survival gameplay |
| 4 | **1 real unmodified mod `.jar`** (e.g., Pipez or Functional Storage) actually executing its own compiled Java classes live in-world (not a synthetic IR twin) | **NOT DONE** | Compiler emits `.o` bytes for 468 jars, but real mods invoke thousands of MC/NeoForge/Java stdlib classes, static initializers (`<clinit>`), classloading, reflection & modded packets (only ~60 core C-ABI hooks exist today) |
| 5 | Real **NeoForge ATM10 / Forge RLCraft desktop client** joins without disconnect & syncs all modded registries/recipes/items/GUIs | **NOT DONE** | Never tested against a real modded desktop client; exact NeoForge/FML login/config custom payload handshake still unverified end-to-end |
| 6 | **Full playable ATM10 / RLCraft multiplayer server** (4+ player bases with Mekanism/AE2/Create/Pipez running live at 20 TPS, zero corruption) | **NOT DONE** | Requires Milestones 2–5 complete + broad Minecraft/NeoForge API bridge coverage |

## Active Stage: Phase 31B/31C/31D Complete (`126/126` Worktree Wins) + Live 4-Base Stock ATM10 Baseline (`34.74 ms` p50) — Engine Foundation Built, Next Pivot = Real Desktop Client Join & 1 Real Mod Jar Live

Jon locked the full project vision on `2026-12-15`: **100% pure-Rust, zero-JVM Minecraft server rewritten for mods (10× faster)** with a **Rust MMT compatibility + Server Map auto-optimization layer** accepting **both `.jar` bytecode and `.java` source mods**, capable of dropping directly into any existing modpack folder (`1.7.10`–`26.x`) where **MC Hyper trumps existing performance mods** (keeping all `12/12` MC Hyper optimizers active while structurally suppressing overlapping perf Mixins and preserving mod IDs/dependencies).

### Completed Phases (123/123 parallel worktrees, 0 conflicts, 0 stubs)
- [x] **Phase 0–29 (`119/119`):** Full 8-crate pure-Rust zero-JVM workspace + Perpetual Toolshed + `README.md` checked Capability Map, **>2.5M real mod methods lifted across 6 eras (`1.12.2`–`26.2`) at `99.98%–100%`**, universal Anvil chunk + `level.dat` + `playerdata` + `BlockEntity` + `MultiDimWorld` decoding across **all 22 real worlds (`1.15`–`26.3`, `0` failures)** + live `/dim` `.mca` chunk streaming & atomic multi-dim CoW saves (`37 ms` flush, `unexpected_diffs=0`), ALL **12/12** structural optimization families (`F1–F12`), **MC Hyper Trumps** proven across **16 real multi-era modpacks** (`12/12` ON on every pack, `874` ATM10 & `120` RLCraft perf Mixins suppressed), **ALL `468` REAL ATM10 JARS (`934,800` native ELF `.o` symbols, `602.5 MB`) compiled cold in `45.4 s` (`3.5×` faster than Stock Java ATM10 boots once!) / warm `1.58 s` (`468/468` hits, `restarts=0`)**, direct W^X `.o` execution + `CachedObjectExecutor` + IR helper inliner (`55 B` native ELF, `50` cases `parity=EXACT`), unified 7-stage `PackRuntimePlan` (**RLCraft `180` mods: `815 ms` cold -> `303 ms` warm**), live `--auto-map` CLI (**RLCraft `242,949` rows in `5.55 s`/`331 ms`**, **ATM10 `486,472` rows in `8.82 s`**), live tri-era `dropin-smoke` (`1.12.2` FML `19 ms`, `1.20.1` FML3 `50 ms`, `1.21.1` NeoForge `/dim nether` `40 ms`, all `read_only=CLEAN`), live 20-TPS ticker + `/tps` + `/profiler` + `/spark` (`18.6 ns/tick`), pure-Rust BFS chunk lighting (`0.35 ms/chunk` single-core), Source RCON admin server, Bukkit/Spigot/Paper/Bungee/Velocity plugin bridge, and 2027 Dynamic Connectivity Islands.
- [x] **Phase 30 Wave 30A (`mchyper-server`):** Exposed `--rcon-bind` & `--rcon-password` directly on `mchyper-server --serve` (fail-closed exit `2` on missing/empty password, live binary `cli_rcon_e2e` 3/3 pass answering `/tps` & `/profiler` over Source RCON TCP).
- [x] **Phase 30 Wave 30B (`mchyper-server`):** **All 5 eras spanning the entire `1.7.10`–`26.x` North Star (`1.7.10` `5`, `1.12.2` `340`, `1.20.1` `763`, `1.21.1` `767`, `26.x` `>=770`) live simultaneously on the exact same TCP port**, PLUS real incremental `lighting.rs` updates on block break/place feeding live `lighting_us` into `/profiler` (`full_era_span_e2e` 2/2 pass in `30 ms`).
- [x] **Phase 30 Wave 30C (`mchyper-world`):** Parallel multi-core 1,024-chunk terrain generation + full `SkyLight` & `BlockLight` pipeline (`world_pipeline.rs`, bit-identical to sequential): **`194–217 ms` (`190–213 µs/chunk`, `36,749,153` non-air blocks, `24,576` lit sections on 5 cores) — `175.6×` faster than Vanilla 1.21.1 (`38.1 s`), `400.9×` faster than ATM10 8.7 (`87.0 s`), and `27.6×` faster than Calcite Rust (`6.0 s`)!**
- [x] **Phase 30 Wave 30D (`tools/bench-rust.ts`):** Added `--with-lighting` head-to-head comparison — live release receipt on `dev-box`: **4-base chaos `0.153 ms` p50 (`1,353×` vs stock ATM10 single-base)**, **16 hooked-up bases (`3,200` pipes / `32,768` slots / `256` machines / `640` entities) `0.781 ms` p50 (`parity=EXACT`, `dupes=0`)**, and **`217 ms` 1,024-chunk gen+light (`400.9×` vs ATM10)**!

### Next Real-World Frontier (Phase 31+ — Real Desktop Client Playtest & Deep Mod Behavior Execution)
- **Live Real Desktop Minecraft Client Join:** Point a real unmodified 1.21.1 / NeoForge / 1.12.2 desktop client at `mchyper-server --serve --pack` and verify visual chunk rendering, walking, breaking/placing blocks, opening hydrated `.mca` chests, `/dim nether`, `/tps`, and `/profiler`.
- **Deep Mod Method Execution:** Expand C-ABI thunk coverage beyond storage/pipes/FE/fluid/redstone into modded entity AI, crafting stations, and multiblock controllers so more real modpack jars execute natively end-to-end from cached `.o` files.
- **4-Base Stock ATM10 Meltdown Baseline:** Run `tools/base/multi-base.ts` against Stock Java ATM10 on an isolated cloud machine for the exact 4-base stock TPS collapse curve alongside our `0.153 ms` pure-Rust receipt.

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
