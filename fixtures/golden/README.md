# Golden traces

A golden trace is an expected result that `tools/parity-diff.ts` compares another trace with. The only one here, `sample-tick-v1.json`, is a small made-up example for that tool. It was not recorded from Minecraft, and nothing in the repository records such traces today, so it says nothing about how well our server matches the game. What the server is scored by is the [truth pack](../../truth-pack/README.md).

```sh
bun tools/parity-diff.ts fixtures/golden/<name>.json <actual.json> [--eps <n>] [--json]
bun tools/parity-diff.ts --negative-control fixtures/golden/<name>.json <broken.json>   # passes only if they differ
```

It prints the first tick and field that differ and never writes a trace.

## Format: `mchyper-trace-v1`

```json
{
  "schema": "mchyper-trace-v1",
  "tolerance": { "posEps": 1e-6, "velEps": 1e-6 },
  "ticks": [
    {
      "tick": 0,
      "blocks": { "0,64,0": "minecraft:stone" },
      "entities": [
        { "id": "e1", "kind": "pig", "pos": [0.5, 64, 0.5], "vel": [0, 0, 0] }
      ],
      "packets": [{ "type": "keep_alive", "id": 1 }],
      "rngDraws": [0.25]
    }
  ]
}
```

- Ticks are compared in rising order of `tick`.
- `blocks` maps a place (`"x,y,z"`) to its block state. Extra and missing places both count as differences.
- Entities are matched by `id`. `pos` may be off by `posEps` and `vel` by `velEps`.
- `packets` are compared in order, and `rngDraws` exactly.
- `NaN` equals nothing, itself included. `Infinity` equals only `Infinity` of the same sign.

## Changing a trace

Never change an expected trace in the same pull request as the code it judges, or broken code could approve its own output. `bun tools/parity-diff.ts --check-guard <base>...HEAD` catches this, and `.github/workflows/checks.yml` runs it on every branch. It fails when one change touches both what judges (`truth-pack/`, this folder, `tools/playable/`, the replay drivers, `.github/`) and what is judged (any `blood-*` folder, `agent/`, `door-two/`). Markdown files count as neither.
