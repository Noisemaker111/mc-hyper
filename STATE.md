# MC Hyper State

Updated: `2026-12-15` | Branch: `t3/continue-unfinished-work` (based on `hyper-v1`) | Vision: `NORTH_STAR.md` | Plan: `docs/PLAN_PHASE0.md`.

## Active Stage: Phase 11 Complete (`48/48` `$0` Ember Wins) — Universal Multi-Era Drop-In Modpack Engine (`1.7.10`–`26.x`)

Jon locked the full project vision on `2026-12-15`: **100% pure-Rust, zero-JVM Minecraft server rewritten for mods (10× faster)** with a **Rust MMT compatibility + Server Map auto-optimization layer** accepting **both `.jar` bytecode and `.java` source mods**, capable of dropping directly into any existing modpack folder (`1.7.10`–`26.x`) and coexisting cleanly with installed performance mods and plugins.

### Completed Phases (48/48 parallel `$0` Ember worktrees, 0 conflicts, 0 stubs)
- [x] **Phase 0–10:** Full 8-crate pure-Rust zero-JVM workspace + Perpetual Toolshed (`cargo-sift`, `crate-shovel`, `mod-scoop`, `aot-bucket`, `parity-diff`, `native-check`, `land`, `src-index`, `gen-layouts`, `bench-rust`), `968,420` real ATM10 methods lifted (`>99.9%` unique coded, `263/263` Server Map ceiling), `1,048,928` bit-identical bytecode hashes, `28.5 MB` 12-family Pack IR Cache (`7.3 ms` census across all 468 ATM10 jars with zero mod names hardcoded), ALL **12/12** structural optimization families (`F1–F12`) proven bit-identical across weird states, `2,663` genuine ATM10 Pipez + Functional Storage methods compiled to `683 KB` native x86-64 code + persistent ELF/COFF `.o` AOT disk cache (`0 ms` warm reloads), first-class `.java` source frontend parity, `ObjectHeap` + GC + F2–F11 C-ABI hooks, BFS lighting + 10k conservation sim, `15,876` ATM10 & `2,809` Vanilla `.mca` chunks audited `0` diffs, `78 ms` 1,024-chunk terrain gen, 2027 Dynamic Connectivity Islands (`2.24×` multi-core, `30,144` cross-island transfers bit-identical), playable `--serve --vanilla` CLI, automated 4-base RCON planner (`tools/base/multi-base.ts`), and **1→16 Hooked-Up Base Scaling Sweep** (`16` bases / `3,200` pipes / `32,768` slots / `256` machines / `640` entities in **`1.17 ms` p50**, `0` dupes, `parity=EXACT`).
- [x] **Phase 11 Wave 11A (`mchyper-mmt`):** Existing modpack folder inspector (`pack_import.rs`), structural coexistence guard (`coexist.rs` — detects installed performance mods/Mixin optimizers/plugins by bytecode/Mixin targets with zero mod names and yields cleanly), and `pack_doctor` CLI proven live on **ATM10 8.7** (`468` mods, `589` mixins, `ReadyWithYields`, `2.25s`), **RLCraft 2.9.3** (`180` 1.12.2 Forge mods + `44` coremods, `180 ms`), **Fabric 1.14.4** (`150` mods, `62 ms`), and **Fabric 26.2** (`150` mods, `294 ms`).
- [x] **Phase 11 Wave 11B (`mchyper-ir`):** Legacy `jsr`/`jsr_w`/`ret` subroutine lifter + branch-edge merge-point stack snapshots in `classfile.rs` — lifted **>2.5M real mod methods across 6 eras (`1.12.2`–`26.2`) at `99.98%–100.00%` verified SSA with ZERO panics**: RLCraft 1.12.2 (`321,139/321,156 = 99.99%`), Fabric 1.14.4 (`211,790/211,790 = 100.00%`), Fabric 1.16.5 (`275,989/275,990 = 100.00%`), Fabric 1.20.1 (`403,447/403,503 = 99.99%`), Fabric 26.2 (`327,235/327,290 = 99.98%`).
- [x] **Phase 11 Wave 11C (`mchyper-proto`):** 9-era protocol adapter (`1.7.10`–`26.1`) + unified mod/plugin channel codec (`FML|HS`, `fml:handshake`, `neoforge:register`, `fabric:registry/sync`, `minecraft:register`, `BungeeCord`, `23/23` tests green).
- [x] **Phase 11 Wave 11D (`mchyper-server`):** Drop-in `--doctor <pack_dir>` (`271 ms` ATM10, `23 ms` RLCraft) and `--serve --pack <pack_dir>` CLI preserving `server.properties`, `config/`, `kubejs/`, and `datapacks/` byte-for-byte across live TCP boot + reboot (`19/19` tests green).

### Next Real-World Frontier (Phase 12+ Drop-In Multi-Era Production Readiness)
- **Legacy + Modern Universal Anvil (`mchyper-world`):** Read/decode/mutate/save pre-flattening (`1.7.10` / `1.12.2` `Blocks`/`Data`/`Add` nibbles) and `1.13–1.17` chunks alongside `1.18–26.x` so dropping MC Hyper into real RLCraft or legacy saves works with `0` diffs.
- **Unified Drop-In Runtime (`mchyper-server`):** Wire `CoexistencePlan`, configurable `VanillaSessionServer` (`server.properties`), multi-era protocol handshake, and `AotDiskCache` directly into `--serve --pack`.
- **Plugin Bridge & Capability Thunks (`mchyper-mmt`, `mchyper-jvmrt`):** Bridge `plugin.yml`/`paper-plugin.yml` commands & events + Java stdlib (`String`/`HashSet`) & `Level`/`BlockEntity`/`IItemHandler` capability C-ABI thunks.
- **Multi-Pack Compatibility Matrix & Live 4-Base Stock ATM10 Meltdown:** Automated multi-era compatibility matrix receipt across all real modpacks on `dev-box`, live 4-base Stock ATM10 comparison, and real Minecraft 1.21.1 client connection proof.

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
