# MC Hyper State

Updated: `2026-12-15` | Branch: `t3/continue-unfinished-work` (based on `hyper-v1`) | Vision: `NORTH_STAR.md` | Plan: `docs/PLAN_PHASE0.md`.

## Active Stage: Phase 9 Complete (`40/40` `$0` Ember Wins) — Ready for Phase 10 (AOT Persistent Object-File Cache, Real ATM10 Native Execution & Live Stock 4-Base Meltdown Receipt)

Jon locked the full project vision on `2026-12-15`: **100% pure-Rust, zero-JVM Minecraft server rewritten for mods (10× faster)** with a **Rust MMT compatibility + Server Map auto-optimization layer** accepting **both `.jar` bytecode and `.java` source mods**.

### Completed Phases (40/40 parallel `$0` Ember worktrees, 0 conflicts, 0 stubs)
- [x] **Phase 0–8:** Full 8-crate pure-Rust zero-JVM workspace + Perpetual Toolshed, `968,420` ATM10 methods lifted (`>99.9%` unique coded, `263/263` Server Map ceiling), `1,048,928` bit-identical bytecode hashes, `15,876` ATM10 & `2,809` Vanilla `.mca` chunks audited `0` diffs, `78 ms` 1,024-chunk terrain gen, compressed live TCP chunk streaming, 2-player broadcast, exact Vanilla 1.21.1 Configuration/gameplay session, `ObjectHeap` + GC + MC thunks, BFS lighting + 10k conservation world sim, 2027 Dynamic Connectivity Islands (`2.24×` multi-core, `30,144` cross-island transfers bit-identical), F1–F5 weird-state passes, and flagship **4-Base Hooked-Up Chaos Benchmark** (`195 µs` p50 / `435 µs` p95, `0` dupes/losses, `parity=EXACT`).
- [x] **Phase 9 Wave 9A (`mchyper-mmt`):** Complete **12/12** structural optimization families (`F6–F12` added alongside `F1–F5`, `51/51` tests green) — **F6 `12×`**, **F7 `2,048×`**, **F8 `312×`**, **F9 `77.5×`**, **F10 `99.9%` doomed pathing skipped (wakes same tick wall breaks)**, **F11 `468×` faster 10k-recipe lookup**, **F12 IR scalarization** — all bit-identical under weird states!
- [x] **Phase 9 Wave 9B (`mchyper-ir`):** 12-family v2 Pack IR Cache (`28.53 MB` for all `968,420` ATM10 methods, `7.3 ms` in-memory census / `96 ms` cold) — with zero mod names hardcoded, automatically surfaced **Ars Nouveau, Create, MineColonies, Mekanism, PneumaticCraft, AE2, and Twilight Forest** in top 10 (`175,880` opt candidates, `81,746` pure parallelizable).
- [x] **Phase 9 Wave 9C (`mchyper-aot`):** Native Cranelift execution over pure-Rust `ObjectHeap` + `BlockPos`/`ItemStack`/`HashMap` thunks + GC AND **bulk native x86-64 machine-code compilation of genuine ATM10 mod JARs**: **`1,236` Pipez methods + `1,427` Functional Storage methods = `2,663` real ATM10 methods compiled to `683,584` bytes of native CPU code with ZERO JVM!**
- [x] **Phase 9 Wave 9D (`tools/`):** Automated 4-base Stock ATM10 RCON planner (`tools/base/multi-base.ts`: `800` Pipez, `256` drawers, `4` AE2 nets, `560` entities, `392` forceloaded chunks, `1,720` commands) + chaos-first `tools/bench-rust.ts` headline receipt (`40/40` tests green).

### Next Stage: Phase 10 — Disk-Cached AOT `.o`/Native Mod Compilation, Full 12-Family Server-Side Runtime Dispatch & Real Client/Mod Integration
- **Wave 10A (`mchyper-aot`):** Add persistent Cranelift **AOT object-file (`.o`) compiler (`cranelift-object`)** + SHA-256 native compilation cache so mod JARs compile ONCE to native object artifacts on disk (cold-booting already-compiled mods in milliseconds with zero JIT warmup!).
- **Wave 10B (`mchyper-jvmrt`):** Wire ALL 12 structural runtime engines (`F1–F12`) into ONE unified pure-Rust `ModHostState` C-ABI dispatcher (`HOOK_F1..F12` + `ObjectHeap` + `WorldStore`) so Cranelift-compiled native mod functions invoke F1–F12 natively!
- **Wave 10C (`mchyper-server`):** Wire **8-base & 16-base Dynamic Island Stress Scaling** + full `VanillaSessionServer` integrated directly into `mchyper-server --serve --vanilla` so real unmodified Minecraft 1.21.1 clients can connect straight to the running server binary (`25565`) into a procedural or real `.mca` world!
- **Wave 10D (`mchyper-ir`):** Expand `.java` source frontend (`java_src.rs`) to support classes with fields, constructors, `for`-each loops, `HashMap`/`Set`, `@SubscribeEvent`, and `@Mixin` so `.java` source mods match `.jar` bytecode mods across real multi-class mod sources!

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
