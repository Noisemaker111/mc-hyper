---
name: server-map
description: Scans, inspects, exercises, and proves structural Server Map mod optimizations for pure-Blood AOT lowering.
---

# Server Map workflow

Use this when working on `tools/map/`, `map/`, or Server Map structural fix families targeting the active pure-Blood (`v0.0.19`) per-mod-hash AOT pipeline (`blood-mod-aot/` atop `blood-jvm/`; design: `docs/server-map.md`). The legacy Rust crates (`crates/mchyper-*`) have been removed; the Java drop-in (`agent/` + `blood-dropin/`) is maintained separately for existing Java modpacks.

## Structural invariant

- Match bytecode shapes, control-flow loops, and JDK/library contracts only; keep zero mod, game, or version names in finder or fix-family logic.
- Verify the invariant and fixture suite after every edit: `bun test tools/lib/map.test.ts`.
- Rebuild compiled fixtures after editing `tools/map/fixtures/src/**`: `bun tools/map/fixtures.ts`.

## Stages (M1 to M4)

- M1 scan (offline, no server): `bun tools/map/scan.ts <mods-dir> --out map/<corpus>.jsonl --expect map/<corpus>.expect.json`.
- M1 hand-review: `bun tools/map/inspect.ts map/<corpus>.jsonl --mods <mods-dir> --finder F1 --random 20 --seed 1` (or `--top 20`, `--class <substring>`).
- M2 exercise: run the lived-in base benchmark (`docs/real-lag.md` scenarios A-G) on a real pack with profiling to attach measured `ms/tick` to `found` rows and rank high-impact targets before writing fixes.
- M3 fix families: implement structural bytecode/IR rewrites in `blood-mod-aot/` keyed by unmodified `.jar` `sha256` and post-Mixin method `shapeHash`, verify bit-for-bit parity against stock HotSpot JDK 21/25 on the real mod JAR, and promote rows to `proven`.
- M4 show and integration: summarize proven rows with `bun tools/map/show.ts map/<corpus>.jsonl`, wire lookup into `blood-server/` + `blood-mod-aot/` with zero startup analysis, and score against the locked truth pack (`bun truth-pack/server/score.ts --door-two`; never boot stock Minecraft yourself).

## Fail-closed rule

- Every rewrite checks post-Mixin bytecode shape at load; any mismatch skips the row and lowers stock behavior.
- Fix algorithms and data structures (for example, an insertion-ordered hash index beside a non-escaping list when `equals`/`hashCode` agree), never a stale result cache in front of slow code.
