# MC Hyper State

Updated: `2026-12-15` | Branch: `t3/continue-unfinished-work` (based on `hyper-v1`) | Vision: `NORTH_STAR.md` | Plan: `docs/PLAN_PHASE0.md`.

## Active Stage: Phase 4 Complete -> Phase 5 Launching (O(1) IndexedVec Fix, Canonical ATM10 ShapeHash, Real Chunk Streaming & Head-to-Head Receipts)

Jon locked the full project vision on `2026-12-15`: **100% pure-Rust, zero-JVM Minecraft server rewritten for mods (10× faster)** with a **Rust MMT compatibility + Server Map auto-optimization layer** accepting **both `.jar` bytecode and `.java` source mods**.

### Completed Phases (20/20 parallel `$0` Ember worktrees, 0 conflicts, 0 stubs)
- [x] **Phase 0–3 (Toolshed, Extractors, Dual IR, MMT, Cranelift JIT, Host ABI, Tick Engine):** 16/16 worktrees landed; 8-crate zero-JVM workspace green on Linux + Windows.
- [x] **Phase 4 Wave 4A (`mchyper-world`):** Flat SoA paletted chunk decoder & 1.21.1 wire section serializer — decoded all **2,809 real Vanilla 1.21.1 chunks (`67,416` sections, `38,307,611` non-air blocks, bedrock verified at `y=-64`)**.
- [x] **Phase 4 Wave 4B (`mchyper-proto`):** Real threshold compression framing (`8 KiB -> 171 B`, `2.09%` ratio), `ChunkData` (`0x27`), `SetCenterChunk` (`0x54`), `SynchronizePlayerPosition` (`0x40`), and 4-version wire adapter (`1.7.10` / `1.12.2` / `1.20.1` / `1.21.1`).
- [x] **Phase 4 Wave 4C (`mchyper-mmt`):** Pure-Rust Mixin weaver (`*.mixins.json`, `@Mixin`/`@Inject`/`@Redirect` conflict fail-closed), unified Forge/NeoForge/Fabric `EventBus`, and **468-jar real ATM10 8.7 zero-JVM audit in 10.18s** (`130,092` classes, `591` mixin configs / `3,267` entries, `683,180` methods lifted to SSA IR, `0` crashes).
- [x] **Phase 4 Wave 4D (`mchyper-server`):** Full end-to-end live `--mods` pipeline inside `mchyper-server` loading BOTH `.jar` and `.java` mods + `2,149`-row ATM10 Server Map, auto-optimizing F1, Cranelift-compiling to native CPU code (`472 B`), and executing live across server ticks (`1.54×` release / `11.99×` debug before incremental `IndexedVec` fix).

### Phase 5 (Current Wave — Real-World Performance Breakthroughs & Playable Streaming Server)
- **Wave 5A (`mchyper-jvmrt`):** Fix O(N²) `IndexedVec::push` full-index rebuild to O(1) incremental maintenance + fast integer hash (`>20×–100×` release F1 speedup, 10k-step fuzzer verified).
- **Wave 5B (`mchyper-ir` + `mchyper-mmt`):** Canonical JVM bytecode `ShapeHash` matching `tools/map/bytecode.ts` & `map/atm10-8.7.jsonl` bit-for-bit, proving `corpus_hits >= 300` across all 468 real ATM10 jars!
- **Wave 5C (`mchyper-server`):** Wire real `SetCompression` + `SetCenterChunk` + decoded `.mca` `ChunkData` (`0x27`) + `SynchronizePlayerPosition` streaming over live TCP in `HyperServer` (joining client receives real Vanilla 1.21.1 terrain chunks compressed over TCP!).
- **Wave 5D (Head-to-Head Benchmark Harness):** Pure-Rust vs Stock Vanilla 1.21.1 / ATM10 8.7 benchmark receipt generator (boot time, 2,809-chunk load, 15,876-chunk save audit, 468-jar scan, tick p50/p95, peak RSS, and release F1 speedup).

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
