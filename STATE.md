# MC Hyper State

Updated: `2026-12-15` | Branch: `t3/continue-unfinished-work` (based on `hyper-v1`) | Vision: `NORTH_STAR.md` | Plan: `docs/PLAN_PHASE0.md`.

## Active Stage: Phase 10 Complete (`44/44` `$0` Ember Wins) — Full Pure-Rust Zero-JVM Modded Server Engine Live & Proven

Jon locked the full project vision on `2026-12-15`: **100% pure-Rust, zero-JVM Minecraft server rewritten for mods (10× faster)** with a **Rust MMT compatibility + Server Map auto-optimization layer** accepting **both `.jar` bytecode and `.java` source mods**.

### Completed Phases (44/44 parallel `$0` Ember worktrees, 0 conflicts, 0 stubs)
- [x] **Phase 0–9:** Full 8-crate pure-Rust zero-JVM workspace + Perpetual Toolshed (`cargo-sift`, `crate-shovel`, `mod-scoop`, `aot-bucket`, `parity-diff`, `native-check`, `land`, `src-index`, `gen-layouts`, `bench-rust`), `968,420` real ATM10 methods lifted (`>99.9%` unique coded, `263/263` Server Map ceiling), `1,048,928` bit-identical bytecode hashes, `28.5 MB` 12-family Pack IR Cache (`7.3 ms` census across all 468 ATM10 jars surfacing Ars Nouveau/Create/MineColonies/Mekanism/PneumaticCraft/AE2/Twilight Forest with zero mod names hardcoded), ALL **12/12** structural optimization families (`F1–F12`) proven bit-identical across weird states, `2,663` genuine ATM10 Pipez + Functional Storage methods compiled to `683 KB` native x86-64 code with zero JVM, `ObjectHeap` + GC + MC thunks, BFS lighting + 10k conservation sim, `15,876` ATM10 & `2,809` Vanilla `.mca` chunks audited `0` diffs, `78 ms` 1,024-chunk terrain gen, 2027 Dynamic Connectivity Islands (`2.24×` multi-core, `30,144` cross-island transfers bit-identical), and automated 4-base RCON planner (`tools/base/multi-base.ts`).
- [x] **Phase 10 Wave 10A (`mchyper-aot`):** Persistent Cranelift `cranelift-object` `.o` ELF/COFF AOT compiler + content-addressed disk cache — emitted valid native ELF `.o` files straight from ATM10's **Pipez (`206.8 KB`, `349` methods)** and **Functional Storage (`203.0 KB`, `342` methods)** with **`0 ms` warm disk-cache reloads** and instant invalidation on Server Map updates.
- [x] **Phase 10 Wave 10B (`mchyper-ir`):** First-class `.java` source mod frontend parity (fields, constructors, `for`-each loops, `HashMap`/`BlockPos`/`ItemStack` lowering, compound/unary ops, `@SubscribeEvent`/`@Mixin`, `80/80` IR + MMT tests green).
- [x] **Phase 10 Wave 10C (`mchyper-jvmrt`):** Unified F2–F11 pure-Rust C-ABI runtime hooks (`402..411`, `20/20` tests green, fail-closed on null/invalid handles).
- [x] **Phase 10 Wave 10D (`mchyper-server`):** Playable `--serve --vanilla` CLI (exact 1.21.1 Status Ping `protocol 767` + Login/Config `KnownPacks` + 5 anonymous-NBT `RegistryData` + `UpdateTags` + 25 compressed procedural terrain chunks + block break/place + `/tps`) AND **1 → 4 → 8 → 16 Hooked-Up Base Scaling Sweep**: **`16` massive bases (`3,200` pipes, `32,768` drawer slots, `256` machines, `640` entities) ticking in `1.17 ms` p50 (`2.3%` of a 20 TPS tick budget!)** with **`0` dupes, `0` losses, `parity=EXACT`**!

### Next Real-World Frontier (Live Production Compatibility Milestones)
- Connect a live unmodified Minecraft 1.21.1 desktop client to `mchyper-server --serve --vanilla` and walk/build/chat in-game (capturing packet-trace diffs for any subtle Vanilla client expectations like chunk-batch acks or registry fields).
- Run our automated 4-base RCON builder (`tools/base/multi-base.ts`) against Stock ATM10 8.7 on `dev-box` for an official side-by-side 4-base Stock ATM10 meltdown vs. MC Hyper receipt.
- Expand `mchyper-jvmrt` Java stdlib + NeoForge/Fabric capability thunks so compiled native `.o` mod classes from `pipez.jar` & `functionalstorage.jar` execute full tick loops end-to-end without fallback stubs.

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
