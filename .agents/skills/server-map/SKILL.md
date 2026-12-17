---
name: server-map
description: Scans, inspects, exercises, and proves structural Server Map mod optimizations.
---

# Server Map workflow

Use this when working on `tools/map/`, `map/`, or Server Map fix families in the pure-Rust runtime (`crates/mchyper-*`; design: `docs/server-map.md`). The legacy Java `client-v1` checkout is not the target runtime.

## Structural invariant

- Match bytecode shapes, control-flow loops, and JDK/library contracts only; keep zero mod, game, or version names in finder or fix-family logic.
- Verify the invariant and fixture suite after every edit: `bun test tools/lib/map.test.ts`, then `bun tools/native-check.ts` for touched `crates/mchyper-*` crates.
- Rebuild compiled fixtures after editing `tools/map/fixtures/src/**`: `bun tools/map/fixtures.ts`.

## Stages (M1 to M4)

- M1 scan (offline, no server): `bun tools/map/scan.ts <mods-dir> --out map/<corpus>.jsonl --expect map/<corpus>.expect.json`.
- M1 hand-review: `bun tools/map/inspect.ts map/<corpus>.jsonl --mods <mods-dir> --finder F1 --random 20 --seed 1` (or `--top 20`, `--class <substring>`).
- M2 exercise: run the lived-in base benchmark (`docs/real-lag.md` scenarios A-G) with profiling to attach real `ms/tick` to `found` rows and rank high-impact targets before writing fixes.
- M3 fix families: implement structural rewrites in `crates/mchyper-ir` / `crates/mchyper-jvmrt` / `crates/mchyper-mmt` keyed by jar `sha256` and method `shapeHash`, verify zero shadow mismatches plus `bun tools/parity-diff.ts --golden <expected> <actual>` parity, and promote rows to `proven`.
- M4 show and integration: summarize proven rows and wire `crates/mchyper-server` lookup with zero startup analysis; prove real-client joins with `bun tools/real-client-test.ts` (see `--help` for `--pack`/`--world`).

## Fail-closed rule

- Every rewrite checks post-mixin bytecode shape at class load; any mismatch skips the row and keeps stock behavior.
- Fix algorithms and data structures (for example, an insertion-ordered hash index beside a non-escaping list when `equals`/`hashCode` agree), rather than caching stale results in front of slow code.
