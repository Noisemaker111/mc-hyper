# MC Hyper State

Updated: `2026-12-15` | Branch: `t3/continue-unfinished-work` (based on `hyper-v1`) | Vision: `NORTH_STAR.md` | Plan: `docs/PLAN_PHASE0.md`.

## Active Stage: Phase 3 Complete -> Phase 4 Launching (Full Live Mod Execution + Chunk Streaming + Real ATM10 Benchmark)

Jon locked the full project vision on `2026-12-15`: **100% pure-Rust, zero-JVM Minecraft server rewritten for mods (10× faster)** with a **Rust MMT compatibility + Server Map auto-optimization layer** accepting **both `.jar` bytecode and `.java` source mods**.

### Completed Phases (16/16 parallel `$0` Ember worktrees, 0 conflicts, 0 stubs)
- [x] **Phase 0 (Toolshed + 8-Crate Skeleton):** `cargo-sift`, `crate-shovel`, `mod-scoop`, `aot-bucket`, `parity-diff`, `native-check`, `land`, `fixtures/golden/`, 8-crate `crates/*` workspace (`warnings = "deny"`, `stubs=0`).
- [x] **Phase 1 (Ground-Truth Extractors + Sub-2s Harness):** `src-index` (`27,978` classes / `321,338` methods / `94,782` fields in `3.2s`), `gen-layouts` (`223` packets, `26,684` block states), pure-Rust `.mca` + NBT save auditor (`2,809` Vanilla chunks / `1.58M` tags in `2.0s`, `15,876` ATM10 chunks / `12.66M` tags in `19.6s`, `0` diffs), `1 ms` TCP loopback client, and 10k-step seeded fuzzers (`0.01–0.28s`) with planted-bug self-checks.
- [x] **Phase 2 (Dual IR + MMT + Cranelift JIT + Runnable Server):** Unified `.class`/`.jar` + `.java` SSA IR (`mchyper-ir`), real 2,149-row ATM10 Server Map + multi-version/loader MMT (`mchyper-mmt`), Cranelift `0.138` native JIT (`200/200` bit-identical, zero JVM), and runnable 1.21.1 pure-Rust server (`716.8 ms` parallel load of `2,809` Vanilla chunks, `45.1 ms` live TCP play + save + reboot + reload E2E).
- [x] **Phase 3 Wave 3A (`mchyper-jvmrt`):** Pure-Rust C-ABI runtime host hooks (stock linear lists, F1 O(1) indexed lists, world block hooks) — **15.52× speedup** (`66.6 ms -> 4.3 ms` at `N=4,000`) with 2,000-op bit-identical parity.
- [x] **Phase 3 Wave 3B (`mchyper-mmt`):** Structural F1 IR rewriter (auto-rewrites visited-list loops to O(1) indexed hooks, negative controls untouched) + unified `.jar`/`.class`/`.java` mod bundle loader + DCE fixpoint fix.
- [x] **Phase 3 Wave 3C (`mchyper-aot`):** Full multi-block Cranelift loop, branch, param & host-call JIT (`compile_with_ctx`) — **21.54× native machine-code speedup** (`41.09 ms -> 1.91 ms` at `N=3,000`, `200 B` native code, zero JVM).
- [x] **Phase 3 Wave 3D (`mchyper-server`):** Deterministic 20 TPS tick engine (`44 µs` p50 / `73 µs` p95 Linux, `0 µs` p50 / `22 µs` p95 Windows), real `.mca` chunk metadata (`2,809` chunks, `DataVersion=3955`, `24` sections), and `parity-diff.ts` `SAME (10 ticks compared)`.

### Next Stage: Phase 4 — Unified Live `--mods` Pipeline, Real Chunk Streaming, Mixin/Event Weaving & Real ATM10 Proof
- Wire `.jar`/`.java` -> `mchyper-mmt` -> `mchyper-aot` -> `mchyper-jvmrt` directly inside `mchyper-server --mods <dir> --map <map.jsonl>` so mods compile to native Cranelift machine code at server boot and execute live on every tick with zero JVM.
- Real Minecraft 1.21.1 Chunk Data (`0x27`) wire encoding & streaming from hydrated `.mca` sections (`mchyper-world` -> `mchyper-proto`) so real/headless clients receive actual terrain sections over TCP.
- Real Mixin (`@Mixin`/`@Inject`/`@Redirect`) & loader event-bus (`@SubscribeEvent` / Fabric callbacks) lowering in `mchyper-ir` + `mchyper-mmt`, plus bulk real ATM10 468-jar structural lifting & F1/F2/F3/F4 corpus coverage audit (`aot-bucket` + release-mode speedup receipts).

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
