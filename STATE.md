# MC Hyper State

Updated: `2026-12-15` | Branch: `t3/continue-unfinished-work` (based on `hyper-v1`) | Vision: `NORTH_STAR.md` | Plan: `docs/PLAN_PHASE0.md`.

## Active Stage: Phase 1 Complete -> Phase 2 Ready (Pure-Rust Zero-JVM Rewrite)

Jon locked the full project vision on `2026-12-15`: **100% pure-Rust, zero-JVM Minecraft server rewritten for mods (10× faster)** with a **Rust MMT compatibility + Server Map auto-optimization layer** accepting **both `.jar` bytecode and `.java` source mods**.

### Completed Phases (8/8 parallel `$0` Ember worktrees, 0 conflicts)
- [x] **Phase 0 (Perpetual Toolshed + 8-Crate Skeleton):** `tools/cargo-sift.ts`, `tools/crate-shovel.ts`, `tools/mod-scoop.ts`, `tools/aot-bucket.ts`, `tools/parity-diff.ts`, `tools/native-check.ts`, `tools/land.ts`, `fixtures/golden/`, 8-crate `crates/*` workspace (`warnings = "deny"`, `stubs=0`).
- [x] **Phase 1 Wave 1A (Extractors):** `tools/src-index.ts` (indexed real Minecraft 1.21.1 server JAR + Mojang mappings: `27,978` classes, `321,338` methods, `94,782` fields in `3.2s`, `ServerLevel` query `0.5s`) + `tools/gen-layouts.ts` (auto-generated `223` packets, `1,060` blocks, `1,333` items, `130` entities, `26,684` block states passing `rustfmt` & `clippy -D warnings`).
- [x] **Phase 1 Wave 1B (Real `.mca` Save Auditor):** `crates/mchyper-world` pure-Rust NBT (all 13 tags) + Anvil `.mca` reader/writer + `real_save_audit` proven on real Vanilla 1.21.1 (`2,809` chunks, `1.58M` tags, `0` diffs in `2.0s`) and real ATM10 8.7 (`15,876` chunks, `12.66M` tags, `0` diffs in `19.6s`) + planted-flip negative control.
- [x] **Phase 1 Wave 1C (Wire Codec & Loopback Client):** `crates/mchyper-proto` full 1.21.1 packet state machine (Handshaking -> Status -> Login -> Config -> Play) + live TCP loopback E2E round-trip in `1 ms` (non-zero mutations + state snapshot + wrong-state rejection).
- [x] **Phase 1 Wave 1D (10k Seeded Fuzzers):** `crates/mchyper-core` conservation-checked `Inventory` & generational spatial `EntityTable` + `crates/mchyper-jvmrt` full mutating `IndexedVec` + 10,000-step deterministic fuzzers (`0.01–0.28s`) with planted-bug self-checks catching every corruption.

### Next Stage: Phase 2 — Real Server Core + Unified `.jar`/`.java` IR + Cranelift AOT
- Generate and wire real vanilla 1.21.1 protocol/registry tables into `mchyper-core` / `mchyper-proto` and run live playable `mchyper-server` accepting real `.mca` worlds + headless/vanilla client connections.
- Build real `.jar` bytecode + `.java` source frontend -> `mchyper-ir` SSA + Server Map F1–F4 IR optimization passes (`mchyper-mmt`).
- Wire `cranelift-jit` / `cranelift-object` native codegen in `mchyper-aot` executing real AOT-compiled mod methods with zero JVM and bit-identical parity against stock.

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
