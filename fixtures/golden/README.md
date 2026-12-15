# Golden traces (read-only)

Golden traces are the committed expected-behaviour fixtures used by
`bun tools/parity-diff.ts` for fast, offline (<1s, no JVM) parity checks.
They are **read-only expected outputs**: parity-diff only reads them, and a
trace is never regenerated as a side effect of a normal diff run.

## Schema: `mchyper-trace-v1`

Each trace is one JSON object:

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

- `ticks` is compared in ascending `tick` order; only the first diverging
  tick and field are reported.
- `blocks` maps a block position key (`"x,y,z"`) to its block state.
- `entities` have a stable `id`; `pos` uses `posEps`, `vel` uses `velEps`.
- `packets` are compared in order (reordering is a divergence).
- `rngDraws` are compared exactly.
- `NaN` never equals anything (including `NaN`); `NaN` vs a finite value
  always diverges. `Infinity` only equals the same-signed `Infinity`.
- See `sample-tick-v1.json` for a minimal deterministic fixture.

## Read-only rule (anti-Goodharting)

Workers and contributors must **never modify anything under
`fixtures/golden/` in the same commit as implementation code** (Rust crates
under `crates/**` or `native/**`, or the checker itself,
`tools/parity-diff.ts`). Changing the expected trace in the same commit that
changes behaviour would let a buggy implementation bless its own output as
"correct" — the fixture would stop measuring anything.

`bun tools/parity-diff.ts --check-guard [git-ref-range]` enforces this
before merge: it exits 1 when one commit/range touches both
`fixtures/golden/**` (or `tools/parity-diff.ts`) and implementation files.
Land golden-trace changes in their own commit, with a diff a reviewer can
inspect on its own merits, after the behaviour change is already proven.

## Populating a trace: `--save-stock-baseline`

A new baseline is captured from **stock** behaviour, not from accelerated
code:

1. Run the stock server course/scenario (no speed-up add-on loaded) with
   the runner's baseline-capture mode (the `--save-stock-baseline` flag on
   the capturing run). It records each tick's blocks, entities, packets and
   RNG draws into a `mchyper-trace-v1` JSON file.
2. Review the captured file (deterministic ids, no wall-clock or random
   timestamps in the trace body) and copy it to
   `fixtures/golden/<name>.json`.
3. Commit **only** that fixture change first, on its own.
4. Verify with `bun tools/parity-diff.ts fixtures/golden/<name>.json <actual.json>`:
   the stock-captured trace compared against itself must report `SAME`,
   and a planted-bug trace checked with `--negative-control` must diverge.
