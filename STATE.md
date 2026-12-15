# MC Hyper state

Live workbench on `hyper-v1` (updated `2026-12-15`). Goal and floor: `NORTH_STAR.md`. Measurements: `PERF.md`. Completed stages and ruled-out experiments: `docs/HISTORY.md`.

## Active focus: Server Map (M1–M4 built; quiet ATM10 proof & promotion next)

Jon shifted the server track on `2026-12-14` to the Server Map (`docs/server-map.md`): run universal bytecode finders and fix families ahead of time over real modpacks, measure and prove every fix per jar hash, and load proven rows as data with zero analysis at server startup.

- M1 landed (`b82eda7`): `bun tools/map/scan.ts` scanned all `468` ATM10 8.7 jars offline and wrote `2,149` `found` rows in `map/atm10-8.7.jsonl` (`F1` `714`, `F2` `71`, `F3` `1,049`, `F4` `315`), matching `7/7` known real-lag cases (`map/atm10-8.7.expect.json`). Known M1 follow-ups: scanner RSS (`8.3 GB`) and `F2` recursive walks.
- M2 landed: merged `lived-in-base` (`tools/base/` + `bench.ts --scenario lived-in`) and built `tools/map/exercise.ts` + `cost.ts`. Live ATM10 8.7 `lived-in-smoke` (`pipes=200,drawers=64`, `results/20261215-214632-pack-atm10-8.7-lived-in-stock-prof.jsonl`) passed every base proof (`200/200` pipes connected, `20/20` destinations fed, `64/64` drawers linked + AE2 import moving items, `40/40` mobs, `100/100` items) and measured real action spikes (`76 ms` quiet p50 -> `207–268 ms` p50 on pipe-place/break, AE2 insert, and controller click, `2,398.5 ms` max).
- G1 + M3 F1 + M4 landed: merged `track-with-mixins` (G1 mixin-safe residual tracking + pass 2 non-final/non-private position barrier), implemented the F1 indexed-list fix family (`IndexedArrayList`/`IndexedLinkedList` with runtime `equals`/`hashCode` guard + shadow verification, byte-exact `ShapeHash`, `ServerMap` loader, `F1Patch`, `tools/map/fix.ts`) and `tools/map/show.ts`. Verified: `35/35` Java tests pass across JDK 8/17/21/25 (JDK + native), vanilla 1.21.1 oracle parity `SAME` (`0/310` entities, `0/5,581` blocks), `ShapeHash` bit-identical TS vs Java (`37/37` fixtures + `54/54` real ATM10 methods), and `352/714` ATM10 F1 rows planned in `map/atm10-8.7.jsonl` (including `5/5` Pipez & Functional Storage expect cases).
- Next: run quiet `map-exercise` (full-size lived-in base attaching `ms/tick` to `map/atm10-8.7.jsonl`) and `map-f1-ab` (interleaved stock vs MC Hyper G1+F1 on ATM10 lived-in base) to promote proven rows, then build `F2`–`F4` fix families and `mmt server` integration.

## Paused unmerged branches

Each paused branch is on `origin` (`lived-in-base` and `track-with-mixins` are now integrated):

| branch | scope | status | next step |
| --- | --- | --- | --- |
| `origin/t3/warm-start` | Stage 7.0 checkpoint/restore fast startup | prototype (`c98afb4`) | paused; revisit when startup work resumes |
| `origin/t3/ram-census` | Stage 6.0 heap root paths and duplicate-array census | dev-box branch (`7b8720c`) | paused; revisit when memory work resumes |

## Queued quiet-machine recipes

Quiet timing runs work from Jon's PC via `compute --need quiet,cpu:16g -- tools/job.sh <recipe>` (Boat.dev, Colab, and GCP are live from PC; `dev-box` only runs `--no-wait` correctness checks).

- `map-exercise`: full ATM10 8.7 lived-in base with profiling, attaching real `ms/tick` to `map/atm10-8.7.jsonl`.
- `map-f1-ab`: interleaved stock vs MC Hyper (`G1` + `F1` map) on ATM10 8.7 lived-in base (`2` repeats).
- `atm10-ticks`: main-thread stage and mod-owner breakdown for ATM10 Load/Super-Heavy vs vanilla 1.21.1 Load.
- `agent-ab`: interleaved stock vs `mc-hyper.jar` on ATM10 Load and Super-Heavy (`3` repeats each).
- `density-fill`: quiet timing for merged `CompiledAquifer` + `CompiledFill` (`3c89899`).
- `census-limits`: multi-thread chunk-gen and ZGC census steps.

## Current baselines (`1,024` new chunks, quiet 8-vCPU)

| server | chunk gen | start-up | peak RAM | notes |
| --- | --- | --- | --- | --- |
| Calcite 26.4 | `5.9–6.1 s` | `<1 s` | `0.3 GB` | Rust vanilla bar (no mods) |
| Vanilla 26.4 | `18.6–19.4 s` | `~16 s` | `1.1 GB` | stock reference |
| Vanilla 1.21.1 | `37.5–38.7 s` | `16–18 s` | `1.1 GB` | ATM10 base version |
| ATM10 8.7 (468 mods) | `86–88 s` | `151–166 s` | `8.0–8.5 GB` | `31%` GC/JIT, `29%` noise/density, `14%` features, `7%` surface |

## Open question for Jon

- Third-party performance mods that ATM10 omits (`C2ME`, `Lithium` NeoForge): include a measured recommendation report, or keep MC Hyper strictly standalone?

## Client track (`client-v1`, PR #2)

Separate rendering track targeting `144+ Hz` on RTX 3070 via hidden desktop (`pc-sandbox`). Heavy-scene profiling ranked mob farms (`3,000` mobs at `38–62 FPS`) as the top drop below `144 Hz`, driven by render-thread Java entity posing and vertex building (`57–69%`), with block-entity rooms second. Next slice: walking-mob baseline on `pc-sandbox` once reachable, then GPU-instanced entities.
