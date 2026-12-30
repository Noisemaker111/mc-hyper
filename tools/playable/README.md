# Playable (survival evening) harness

Self-contained 72-check live survival verification harness (36 steps x 2 servers: `ours` and `stock` 1.21.1), ported from `Noisemaker111/mc-client-hyper` so `mc-hyper` is the single Hyper MC repository.

```sh
bun tools/playable/playable.ts [--json <file>] [--marks <file>]
bun tools/playable/step.ts <ours|stock> <step>
bun tools/playable/step.ts build
```

Lives under `tools/playable/` (outside `truth-pack/**`, which is locked by `truth-pack/server/MANIFEST`).

## How it works

- `vanilla/setup.sh` fetches and SHA-1-verifies vanilla 1.21.1 (`client.jar`, mappings, libs) into `~/.mmt/game/1.21.1` (outside Git).
- `vanilla/build.sh` compiles the windowless vanilla 1.21.1 client driver (`vanilla/Drive.java`) using only:
  - `vanilla/stubs/*.java` — minimal LWJGL/OpenGL/GLFW/AL stubs
  - `vanilla/ask/{Vanilla,AskEntities,AskScreens,AskItems,World}.java` — the exact 5-file closure required by `Drive.java` (`Stage`, `EveryScreen`, `Vanilla`).
  - Explicitly excludes the dropped hand-typed `AskControls.java` and `AskHandles.java`.
- `step.ts` builds our client (`blood-client`) and our server (`mchyper_blood.main` directly from this repo), starts a fresh server per run, taps TCP packets with `wire.ts`, feeds identical tick-by-tick inputs to vanilla's driver and our `--puppet` client, and exits 0 only when both sent packets and held client state match.
- `playable.ts` runs all 36 steps from `steps.tsv` across `ours` and `stock` (72 checks total) and writes optional `--json` / `--marks` outputs. Steps with an empty comparer column fail honestly until implemented.
