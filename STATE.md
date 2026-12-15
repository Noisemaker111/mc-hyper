# MC Hyper state

Live workbench on `hyper-v1` (updated `2026-12-15`). Goal and floor: `NORTH_STAR.md`. Measurements: `PERF.md`. Completed stages and ruled-out experiments: `docs/HISTORY.md`.

## Active focus: Server Map (M1 done, M2–M4 next)

Jon shifted the server track on `2026-12-14` to the Server Map (`docs/server-map.md`): run universal bytecode finders and fix families ahead of time over real modpacks, measure and prove every fix per jar hash, and load proven rows as data with zero analysis at server startup.

- M1 landed (`b82eda7`): `bun tools/map/scan.ts` scanned all `468` ATM10 8.7 jars offline and wrote `2,149` `found` rows in `map/atm10-8.7.jsonl` (`F1` `714`, `F2` `71`, `F3` `1,049`, `F4` `315`), matching `7/7` known real-lag cases (`map/atm10-8.7.expect.json`). Random hand-check put `F1` true positives at `3/20`, confirming M2 profiling should rank candidates before fixing. Known M1 follow-ups: scanner RSS (`8.3 GB`) and `F2` recursive walks.
- Next (M2): finish and merge `origin/t3/lived-in-base` so `bench.ts` runs real player bases (`docs/real-lag.md` scenarios A–G), then build `exercise.ts` to attach real ms/tick to `map/atm10-8.7.jsonl` rows.
- After M2 (M3 -> M4): implement the `F1` fix family (shadow-verified hash index beside non-escaping lists) in `agent/` with oracle parity, then `F2`–`F4`, `show.ts`, and `mmt server` integration.

## Paused unmerged branches

All work paused cleanly on Jon's word (`2026-12-14`); each branch is pushed on `origin` and ready to review or resume:

| branch | scope | status | next step |
| --- | --- | --- | --- |
| `origin/t3/lived-in-base` | `tools/base` builder + lived-in base scenario in `bench.ts` | WIP, unproven (`05094cd`) | finish correctness smoke and merge for M2 |
| `origin/t3/track-with-mixins` | G1 mixin-safe entity tracking + non-private position barrier | coded (`06af3d4`) | verify shadow + oracle on ATM10, then merge |
| `origin/t3/warm-start` | Stage 7.0 checkpoint/restore fast startup | prototype (`c98afb4`) | paused; revisit when startup work resumes |
| `origin/t3/ram-census` | Stage 6.0 heap root paths and duplicate-array census | dev-box branch (`7b8720c`) | paused; revisit when memory work resumes |

## Queued quiet-machine recipes

Quiet timing runs work from Jon's PC via `compute --need quiet,cpu:16g -- tools/job.sh <recipe>` (Boat.dev, Colab, and GCP are live from PC; `dev-box` only runs `--no-wait` correctness checks).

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
