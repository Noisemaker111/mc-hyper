# MC Hyper State

Updated: `2026-12-15` | Branch: `t3/continue-unfinished-work` (based on `hyper-v1`) | Vision: `NORTH_STAR.md` | Plan: `docs/PLAN_PHASE0.md`.

## Active Stage: Phase 0 Complete -> Phase 1 Ready (Pure-Rust Zero-JVM Rewrite)

Jon locked the full project vision on `2026-12-15`: **100% pure-Rust, zero-JVM Minecraft server rewritten for mods (10× faster)** with a **Rust MMT compatibility + Server Map auto-optimization layer** accepting **both `.jar` bytecode and `.java` source mods**.

### Phase 0 Perpetual Toolshed (DONE — 4/4 parallel `$0` Ember worktrees, 0 conflicts)
- [x] **Wave 0A:** `tools/cargo-sift.ts` (deduped `<=8`-error Cargo JSON sift) + `tools/crate-shovel.ts` (`cargo metadata` DAG & disjoint brief scope checker).
- [x] **Wave 0B:** `tools/mod-scoop.ts` (`<=2 KB` `.jar`/`.class`/`.java` IR/Mixin/symbol scoop) + `tools/aot-bucket.ts` (tiered AOT regression bucket + anti-stub gate, `28` fixtures, `stubs=0`).
- [x] **Wave 0C:** `tools/parity-diff.ts` (first-divergence golden differ + `--negative-control` + read-only `fixtures/golden/` anti-Goodharting guard).
- [x] **Wave 0D:** 8-crate pure-Rust workspace (`crates/*`, `warnings = "deny"`, `34` Rust tests, clippy clean, `mchyper-server 0.1.0 (pure Rust, zero JVM)`) + `tools/native-check.ts` + `tools/land.ts`.

### Next Stage: Phase 1 — Ground-Truth Extractors & Sub-2s Verification Harness
- Auto-generated vanilla/mod wire & registry tables (`mchyper-proto`, `mchyper-core`) from pinned Minecraft/mod artifacts with non-zero round-trip tests per packet.
- Whole-engine decompiled source index for instant symbol lookups (no serial bytecode hunts).
- Sub-second headless loopback wire client (`mchyper-proto`) proving login -> gameplay -> save -> reload in `<2s`.
- Real `.mca` world/save auditor (`mchyper-world`) + 10k-step seeded property fuzzer with planted-bug self-check.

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
