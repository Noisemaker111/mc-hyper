# MC Hyper State

Updated: `2026-12-15` | Branch: `t3/continue-unfinished-work` (based on `hyper-v1`) | Vision: `NORTH_STAR.md` | Plan: `docs/PLAN_PHASE0.md`.

## Active Stage: Phase 2 Complete -> Phase 3 Ready (End-to-End Mod Pipeline & Real-World Parity)

Jon locked the full project vision on `2026-12-15`: **100% pure-Rust, zero-JVM Minecraft server rewritten for mods (10× faster)** with a **Rust MMT compatibility + Server Map auto-optimization layer** accepting **both `.jar` bytecode and `.java` source mods**.

### Completed Phases (12/12 parallel `$0` Ember worktrees, 0 conflicts, 0 stubs)
- [x] **Phase 0 (Toolshed + 8-Crate Skeleton):** `cargo-sift`, `crate-shovel`, `mod-scoop`, `aot-bucket`, `parity-diff`, `native-check`, `land`, `fixtures/golden/`, 8-crate `crates/*` workspace (`warnings = "deny"`, `stubs=0`).
- [x] **Phase 1 (Ground-Truth Extractors + Sub-2s Harness):** `src-index` (`27,978` classes / `321,338` methods / `94,782` fields in `3.2s`), `gen-layouts` (`223` packets, `26,684` block states), pure-Rust `.mca` + NBT save auditor (`2,809` Vanilla chunks / `1.58M` tags in `2.0s`, `15,876` ATM10 chunks / `12.66M` tags in `19.6s`, `0` diffs), `1 ms` TCP loopback client, and 10k-step seeded fuzzers (`0.01–0.28s`) with planted-bug self-checks.
- [x] **Phase 2 Wave 2A (`mchyper-ir`):** Unified `.class`/`.jar` bytecode + `.java` source dual frontend lowering BOTH into the exact same verified typed SSA IR + structural `ShapeHash` (proven on real compiled `Network.class`, deflated `.jar`, and `Network.java`).
- [x] **Phase 2 Wave 2B (`mchyper-mmt`):** Multi-version (`1.7.10`–`26.x`) & multi-loader (`Forge`/`NeoForge`/`Fabric`/`Quilt`/source) hook abstraction, real `map/atm10-8.7.jsonl` loader (`2,149` rows, `352` proven F1 active, `1,797` fail-closed), and structural IR optimizer.
- [x] **Phase 2 Wave 2C (`mchyper-aot`):** Real Cranelift `0.138` native machine-code JIT (zero JVM!), differentially verified **200/200 bit-identical** against reference IR interpreter (`7,238` native code bytes emitted).
- [x] **Phase 2 Wave 2D (`mchyper-server`):** Runnable pure-Rust 1.21.1 server with auto-generated tables (`223` packets, `1,060` blocks, `1,333` items, `130` entities, `26,684` block states), `45.1 ms` live TCP play + save + reboot + reload E2E, and `716.8 ms` parallel load of real `2,809`-chunk Vanilla 1.21.1 world.

### Next Stage: Phase 3 — End-to-End Mod Compilation & Execution Inside Live `mchyper-server`
- Wire `mchyper-ir` (all new control-flow + `List*` + `CallHost` ops) -> `mchyper-mmt` (F1 `IndexedVec` IR rewrite + multi-version hook binding) -> `mchyper-aot` (Cranelift loops, branches, and `extern "C"` calls into `mchyper-jvmrt::IndexedVec` and `mchyper-world`)!
- Boot `mchyper-server --mods <jar-or-java-dir>` loading BOTH `.jar` AND `.java` mods at startup, auto-optimizing matching F1 shapes via the Server Map, AOT-compiling them to native machine code via Cranelift, and executing real mod hooks inside the 20 TPS tick loop with zero JVM!
- Benchmark AOT-compiled native F1 `IndexedVec` mod loop vs unoptimized linear `List.contains` loop AND vs Stock JVM baseline!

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
