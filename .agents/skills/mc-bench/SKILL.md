---
name: mc-bench
description: Runs preflighted Minecraft benchmarks, profiles, parity checks, and quiet A/B jobs.
---

# MC Hyper benchmark and proof workflow

Use this when running tests, profiling a server, verifying parity, or dispatching quiet timing jobs.

## Pick the right tier

- Fast cross-platform check (`<1s` on Windows or Linux): `bun run test:fast` (lint, map finders, profile, density summary, status).
- Full Linux unit suite (`~35s` on `dev-box`): `bun test tools/lib` and `cargo test --release -p mchyper`.
- Tool smoke suite (matches `.github/workflows/tools.yml`): `bun tools/job.ts smoke`.
- Correctness check on `dev-box` (`ssh t3`, `~/Projects/mc-hyper`): pass `--no-wait` for non-timed checks; `tools/lib/lock.ts` still serializes the single host server slot so two JVMs never stack alongside live ARK servers.
- Quiet timed A/B (evidence for `PERF.md`): run from Jon's PC via `compute --need quiet,cpu:16g -- tools/job.sh <recipe>`. List recipes with `bun tools/job.ts --list`.

## Adding inputs or recipes

- Add new timed jobs as committed recipes in `tools/jobs.ts` and invoke via `tools/job.sh <recipe>`; preflight checks every step before acquiring locks or downloading (exit `2` on missing requirements).
- Pin new game jars, JDKs, loaders, or modpacks with checksums via `bun tools/pin.ts` (`tools/manifest.toml`).
- Compare only JSONL rows produced by the same job id in `results/`.

## Parity and profiling rules

- Verify parity before claiming any speedup: `bun tools/oracle.ts run --target <t> --agent build/mc-hyper.jar --name hyper` then `bun tools/oracle.ts compare <stock>/snap.json <hyper>/snap.json`.
- Profile JVMs on `dev-box` with async-profiler `itimer` mode or JFR (`perf` is blocked by `perf_event_paranoid=4`).
- Hard-link pack directories (`tools/lib/proc.ts` `linkTree`), keeping `mods/` and `libraries/` real files so NeoForge mixin configs load cleanly.
