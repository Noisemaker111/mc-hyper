# MC Hyper State

Updated: `2026-12-15` | Branch: `t3/continue-unfinished-work` (based on `hyper-v1`) | Vision: `NORTH_STAR.md` | Plan: `docs/PLAN_PHASE0.md`.

## Active Stage: Phase 0 — Micro-to-Macro Rewrite Tooling (Pure-Rust Zero-JVM Pivot)

Jon locked the full project vision on `2026-12-15`: **100% pure-Rust, zero-JVM Minecraft server rewritten for mods (10× faster)** with a **Rust MMT compatibility + Server Map auto-optimization layer** accepting **both `.jar` bytecode and `.java` source mods**. Per Jon's directive, we consulted OpenARK (`33.4 GB -> 4.3 GB`, `28/28` `$0` Ember wins) and Tokens & Context (49.7B-token forensics) first and are building the Phase 0 Perpetual Toolshed before bulk server/compiler code.

### Phase 0 Workbench (4 parallel `$0` Ember worktrees)
- [ ] **Wave 0A:** `tools/cargo-sift.ts` (compact `<=8`-error Cargo JSON sift) + `tools/crate-shovel.ts` (`cargo metadata` DAG & disjoint ownership checker).
- [ ] **Wave 0B:** `tools/mod-scoop.ts` (`<=2 KB` `.jar`/`.java` IR/Mixin/symbol scoop) + `tools/aot-bucket.ts` (tiered `.jar`+`.java` AOT regression bucket + anti-stub gate).
- [ ] **Wave 0C:** `tools/parity-diff.ts` (first-divergence golden bucket + read-only `fixtures/golden/` anti-Goodharting guard).
- [ ] **Wave 0D:** `crates/*` pure-Rust workspace skeleton (`warnings = "deny"`) + `tools/native-check.ts` (batched local/cloud Rust+TS gate) + `tools/land.ts` (batch worktree lander).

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
