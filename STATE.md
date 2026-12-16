# MC Hyper State

Updated: `2026-12-15` | Branch: `t3/continue-unfinished-work` (based on `hyper-v1`) | Vision: `NORTH_STAR.md` | Plan: `docs/PLAN_PHASE0.md`.

## Active Stage: Phase 5 Complete -> Phase 6 Launching (Zero-Alloc `IndexedVec`, >90% Bytecode Lifter, Procedural Terrain & Multi-Player Broadcast)

Jon locked the full project vision on `2026-12-15`: **100% pure-Rust, zero-JVM Minecraft server rewritten for mods (10× faster)** with a **Rust MMT compatibility + Server Map auto-optimization layer** accepting **both `.jar` bytecode and `.java` source mods**.

### Completed Phases (24/24 parallel `$0` Ember worktrees, 0 conflicts, 0 stubs)
- [x] **Phase 0–4 (Toolshed, Extractors, Dual IR, MMT, Cranelift JIT, Host ABI, Tick Engine, Chunk Palette, Mixin/Events, Live `--mods` Server):** 20/20 worktrees landed; 8-crate zero-JVM workspace green on Linux + Windows.
- [x] **Phase 5 Wave 5A (`mchyper-jvmrt`):** Incremental O(1) `IndexedVec` index maintenance + zero-dep FX hasher (`live_mod_e2e` release `354 µs -> 152 µs`, `2.33×`; new 10k-step alternating fuzz green). Surfaced next speedup target: per-key `Vec<usize>` heap allocation (`4,000` mallocs) -> inline `Single(usize) | Many(Vec<usize>)`.
- [x] **Phase 5 Wave 5B (`mchyper-ir`):** Pure-Rust canonical JVM bytecode `ShapeHash` (zero-dep SHA-256) — **100% bag-equal to TypeScript across all `1,048,928` coded ATM10 methods (`0` diffs!)**, jumping real ATM10 `corpus_hits` from `0 -> 124` (`153` `map_hits`, `10.8s` over all 468 jars).
- [x] **Phase 5 Wave 5C (`mchyper-server`):** Real live TCP compressed chunk streaming (`SetCompression` + `SetCenterChunk` + `ChunkDataPacket` `0x27` + `SynchronizePlayerPosition`) — streamed **25 real Vanilla 1.21.1 terrain chunks** (`470.8 KB` raw -> `91.2 KB` compressed, `19.38%` wire ratio) over live TCP in **373 ms**.
- [x] **Phase 5 Wave 5D (`tools/bench-rust.ts`):** Head-to-head pure-Rust vs Stock benchmark receipt harness (`32/32` tests pass; bare cold boot `4 ms` / `2.38 MB` RSS, `1 µs` p95 empty ticks, Vanilla save audit `2.06s`, ATM10 468-jar audit `12.8s`).

### Phase 6 (Final Performance, Coverage & Playable Multi-Player Wave)
- **Wave 6A (`mchyper-jvmrt`):** Zero-alloc inline `Positions::Single(usize) | Many(Vec<usize>)` eliminating 4,000 tiny `malloc`s per visited-list loop (`>10×` release F1 speedup, 10k-step fuzzer verified).
- **Wave 6B (`mchyper-ir`):** Expand JVM bytecode lifter to field/array/switch/float/double/long opcodes so ATM10 lifted methods climb from `683k` (`63%`) to `>950k` (`>90%`) and `corpus_hits` climbs toward `263/263` fixed rows!
- **Wave 6C (`mchyper-world`):** Pure-Rust procedural terrain generator (deterministic seeded overworld bedrock/deepslate/stone/dirt/grass + Anvil `.mca` chunk writer) so empty worlds boot instantly into playable terrain and pass `real_save_audit` with `0` diffs.
- **Wave 6D (`mchyper-server`):** Multi-player concurrent TCP broadcast (`BlockUpdate` broadcast to all connected players, procedural fresh-world generation fallback, and 2-player concurrent live TCP E2E proof!).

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
