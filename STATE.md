# MC Hyper State

Updated: `2026-12-16` | Branch: `t3/continue-unfinished-work` (based on `hyper-v1`) | Vision: `NORTH_STAR.md` | Plan: `docs/PLAN_PHASE0.md`.

## Active Stage: Phase 26 Complete (**`108/108` Straight Worktree Wins, `0` Conflicts, `0` Stubs**) — Live Multi-Era 1.12.2 Forge FML RLCraft (`8 ms`) + Live 1.21.1 NeoForge ATM10 `/dim nether` (`39 ms`), Zero-Cranelift Warm Server Boot & IR Helper Inliner

Jon locked the full project vision on `2026-12-15`: **100% pure-Rust, zero-JVM Minecraft server rewritten for mods (10× faster)** with a **Rust MMT compatibility + Server Map auto-optimization layer** accepting **both `.jar` bytecode and `.java` source mods**, capable of dropping directly into any existing modpack folder (`1.7.10`–`26.x`) where **MC Hyper trumps existing performance mods** (keeping all `12/12` MC Hyper optimizers active while structurally suppressing overlapping perf Mixins and preserving mod IDs/dependencies).

### Completed Phases (108/108 parallel worktrees, 0 conflicts, 0 stubs)
- [x] **Phase 0–25 (`104/104`):** Full 8-crate pure-Rust zero-JVM workspace + Perpetual Toolshed + `README.md` checked Capability Map, **>2.5M real mod methods lifted across 6 eras (`1.12.2`–`26.2`) at `99.98%–100%`**, universal Anvil chunk + `level.dat` + `playerdata` + `BlockEntity` + `MultiDimWorld` decoding across **all 22 real worlds (`1.15`–`26.3`, `0` failures)** + multi-dimension parallel ticking + **37 ms surgical CoW `.mca` flush (`unexpected_diffs=0`)** + transactional `WorldSaveCoordinator`, ALL **12/12** structural optimization families (`F1–F12`), **MC Hyper Trumps** proven across **16 real multi-era modpacks** (`12/12` ON on every pack, `874` ATM10 & `120` RLCraft perf Mixins suppressed), **ALL `468` REAL ATM10 JARS (`934,800` native ELF `.o` symbols, `602.5 MB`) compiled cold in `45.4 s` (`3.5×` faster than Stock Java ATM10 boots once!) / warm `1.58 s` (`468/468` hits, `restarts=0`)**, direct W^X `.o` execution + `CachedObjectExecutor` (Linux ELF & Windows COFF, zero Cranelift), live `--auto-map` CLI (**RLCraft `180` jars -> `242,949` rows in `5.55 s` cold / `331 ms` warm**; **ATM10 `468` jars -> `486,472` rows in `8.82 s` cold**), live 20-TPS background ticker + `/tps` + `/profiler` + `/spark` (`18.6 ns/tick`), ATM10 `MCHREG01` content cache (`113 ms` warm), all `204` ATM10 KubeJS scripts (`119 ms`), AT/AW scan (`3,045` rules in `290 ms`), Bukkit/Spigot/Paper/Bungee/Velocity plugin bridge, and 2027 Dynamic Connectivity Islands (`16` hooked-up bases / `3,200` pipes / `32,768` slots in **`1.12 ms` p50**, `parity=EXACT`).
- [x] **Phase 26 Wave 26A (`mchyper-server`):** Live protocol auto-detect on `VanillaSessionServer` serving **1.12.2 Forge FML (protocol `340`) AND 1.21.1 (protocol `767`) simultaneously on the same TCP port**, plus live `/dim <overworld|nether|end|ns:name>` portal travel sending real 1.21.1 `RespawnS2C` (`0x47`) with exact Nether 8:1 / End coordinates (`multi_era_and_dim_e2e` 3/3 pass).
- [x] **Phase 26 Wave 26B (`mchyper-server`):** Wired zero-Cranelift `CachedObjectExecutor` + full C-ABI hook symbol table (`1..=563`) into `DropInServer` (`warm_cached_exec_e2e`: cold compile -> warm reboot lazy-executes cached `.o` symbols directly from disk with zero pack mutation).
- [x] **Phase 26 Wave 26C (`mchyper-ir`):** Pure-Rust intra-module small-helper inliner, fixed-point constant folder/algebraic simplifier, and pure DCE (`inline_pass.rs`, fail-closed `IrFunc::verify()`, 50-input semantic parity & side-effect preservation proofs, `38/38` `mchyper-ir` tests pass).
- [x] **Phase 26 Wave 26D (`tools/client-probe.ts`):** Added `--protocol 340 --fml` and `--test-dim` probes — proven live in release mode on `dev-box`: **real RLCraft 2.9.3** (180 Forge 1.12.2 mods, protocol `340` FML: `fml_mods=73`, `motd="2.9 :)"` in **`9 ms`**, Play join + `/tps` in **`8 ms`**!) AND **real ATM10 8.7** (468 NeoForge mods + 15,876-chunk world, 2 NeoForge clients: `move_ok=true chest_ok=true dim_ok=true cmd_reply=OK` in **`39 ms`**!).

### Next Real-World Frontier (Phase 27 — Inline Pass Inside AOT Pipeline, Real 1.20.1 (Protocol 763) Wire Adapter, Live Chunk Streaming Over `/dim` Portals, & Automated 4-Base Live Server Stress Proof)
- **Inline Pass Inside AOT & IR Pipeline (`mchyper-aot`):** Run Phase 26C's `optimize_module` before Cranelift lowering so small Java helper/getter indirections fold away directly into native `.o` machine code!
- **Real 1.20.1 (Protocol `763`, Forge 1.20.1 / Fabric 1.20.1) Wire Codec (`mchyper-proto`):** Add the third biggest modded Minecraft era (`1.20.1`, protocol `763`) alongside `1.12.2` (`340`) and `1.21.1` (`767`)!
- **Live Destination-Chunk Streaming on `/dim` + Real Multi-Dim Persistence (`mchyper-server`):** Wire `MultiDimWorld` into `VanillaSessionServer` so `/dim nether|end` streams real `.mca` destination chunks + hydrates destination BlockEntities + saves all visited dimensions atomically on `/save-all`!
- **Multi-Era Live Smoke Matrix (`tools/dropin-smoke.ts`):** Extend `dropin-smoke.ts` with `--protocol 340 --fml` and `--test-dim` so one command verifies BOTH 1.12.2 Forge FML RLCraft AND 1.21.1 NeoForge ATM10 end-to-end!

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
