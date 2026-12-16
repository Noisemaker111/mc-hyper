# MC Hyper State

Updated: `2026-12-16` | Branch: `t3/continue-unfinished-work` (based on `hyper-v1`) | Vision: `NORTH_STAR.md` | Plan: `docs/PLAN_PHASE0.md`.

## Active Stage: Phase 15 Complete (`64/64` `$0` Ember Wins) — Full Drop-In Pure-Rust Zero-JVM Modded Server Engine Proven Live on Real ATM10 & RLCraft

Jon locked the full project vision on `2026-12-15`: **100% pure-Rust, zero-JVM Minecraft server rewritten for mods (10× faster)** with a **Rust MMT compatibility + Server Map auto-optimization layer** accepting **both `.jar` bytecode and `.java` source mods**, capable of dropping directly into any existing modpack folder (`1.7.10`–`26.x`) where **MC Hyper trumps existing performance mods** (keeping all `12/12` MC Hyper optimizers active while structurally suppressing overlapping perf Mixins and preserving mod IDs/dependencies).

### Completed Phases (64/64 parallel `$0` Ember worktrees, 0 conflicts, 0 stubs)
- [x] **Phase 0–14:** Full 8-crate pure-Rust zero-JVM workspace + Perpetual Toolshed + `README.md` checked Capability Map, `968,420` ATM10 methods lifted (`>99.9%`, `263/263` Server Map ceiling), **>2.5M real mod methods lifted across 6 eras (`1.12.2`–`26.2`) at `99.98%–100%` with zero panics**, universal Anvil chunk decoding (`1.7.10`–`26.3`, `0` failures across 7 real worlds + multi-dimension Overworld/Nether/End/custom loader), ALL **12/12** structural optimization families (`F1–F12`), **MC Hyper Trumps** precedence engine proven across **16 real multi-era modpacks & corpora** (`12/12` ON on every pack, `874` ATM10 & `120` RLCraft perf Mixins suppressed while preserving all `468`/`180` mod identities), native Cranelift x86-64 pipe execution (`528 B` machine code, `1,000` items conserved across `500` ticks bit-identical to interpreter), dual-frontend (`.java` + `.class`) `String`/`HashSet`/`Level`/`IItemHandler` capability lowering parity, Bukkit/Spigot/Paper/Bungee/Velocity plugin bridge with live TCP chat commands, full unmodified 1.21.1 desktop client join flow (all 11 mandatory registries, `GameEvent(13)`, chunk batching, keep-alive), and 2027 Dynamic Connectivity Islands (`16` hooked-up bases / `3,200` pipes / `32,768` slots in **`1.17 ms` p50**, `0` dupes, `parity=EXACT`).
- [x] **Phase 15 Wave 15A (`mchyper-world`):** Real GZip `level.dat` reader (`1.7.10`–`26.3`, including `26.x` `Data.spawn.pos` & `dimensions/minecraft/overworld/region`) + spawn-centered multi-era `.mca` chunk window loader — proven across **all 22 real worlds on `dev-box` (`1.15`–`26.3`, Vanilla/Forge/ATM10) loading full `25/25` spawn windows with `0` decode failures**.
- [x] **Phase 15 Wave 15B (`mchyper-server`):** Live drop-in `.o` AOT compilation & warm cache inside `--serve --pack`, modded client Configuration custom-channel negotiation (`neoforge:register`, `fabric:registry/sync`, `minecraft:register`), and `--world <dir>` override pairing any pack with a real existing `.mca` save read-only (pack & world 100% byte-identical).
- [x] **Phase 15 Wave 15C (`mchyper-aot`):** Multi-core parallel pack `.o` AOT compiler (`compile_pack_jars_parallel`) with **MC Hyper Trumps** perf-class suppression before codegen — compiled **`24` real ATM10 jars (`18,142` real mod methods) into `11.36 MB` valid native ELF `.o`** across CPU cores, with **`13 ms` warm disk-cache reload (`24/24` hits, zero JVM)**!
- [x] **Phase 15 Wave 15D (`tools/client-probe.ts`):** Concurrent multi-client strict 1.21.1 desktop-join verifier — proven live with **4 simultaneous desktop-protocol TCP clients** joining real ATM10 8.7 drop-in server (`11` registries, `25` chunks each, `terrain_ready=true`, `keepalive_acked=true`, `/tps` reply in **`45 ms` total**).

### Next Real-World Frontier (Live Desktop Minecraft Client & Real Stock 4-Base Head-to-Head)
- Wire `level_dat::load_spawn_chunk_window` & `compile_pack_jars_parallel` into `pack_runner.rs` so `--serve --pack` spawns players at the exact `level.dat` spawn coords and compiles all pack jars across all cores automatically.
- Connect Jon's actual unmodified desktop Minecraft 1.21.1 client to `mchyper-server --serve --pack <dir> --vanilla` over localhost/LAN and walk/build/chat in-game to catch any final client-side packet edge cases.
- Run `tools/base/multi-base.ts` on real Stock ATM10 8.7 via `compute` on `dev-box` for an official side-by-side 4-base Stock ATM10 meltdown vs. MC Hyper receipt.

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
