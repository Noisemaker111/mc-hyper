---
name: mc-bench
description: Runs preflighted Minecraft benchmarks, profiles, parity checks, and quiet A/B jobs for the pure-Rust server.
---

# MC Hyper benchmark and proof workflow

Use this when running tests, profiling `crates/mchyper-*`, verifying parity, or dispatching quiet timing jobs. The target server is 100% pure Rust (`crates/mchyper-*`), not the legacy Java `client-v1` checkout.

## Pick the right tier

- Fast cross-platform check (`<1s` on Windows or Linux): `bun run test:fast` (lint, map finders, profile, density summary, status, tool unit checks).
- Full pure-Rust workspace gate: `bun tools/native-check.ts` (cargo check/test across `crates/mchyper-*`); add `--clippy` for warnings-as-errors lint and `--ts` for the TypeScript fast gate.
- Tool smoke suite (matches `.github/workflows/tools.yml`): `bun tools/job.ts --list`, then `bun tools/job.ts smoke` or `bun tools/job.ts rust-check`.
- Real unmodified desktop-client proof: `bun tools/real-client-test.ts --client-dir <dir> --spawn-server target/release/mchyper-server --pack <pack-dir> --world <world-dir>` (see `--help`; exits 0 only on a clean client-side play entry that holds with no disconnect or exception).
- Parity check: `bun tools/parity-diff.ts --golden <expected.json> <actual.json>` (or positional `<expected> <actual>`), with `--check-guard` before merge and `--negative-control` when changing the checker.
- Quiet timed jobs (evidence for receipts in `results/`): run from Jon's PC via `compute --need quiet,cpu:16g -- tools/job.sh <recipe>`; list recipes with `bun tools/job.ts --list`.

## Adding inputs or recipes

- Add new timed or CI jobs as committed recipes in `tools/jobs.ts` and invoke via `tools/job.sh <recipe>`; preflight checks every step before acquiring locks or downloading (exit `2` on missing requirements).
- Pin new game jars, JDKs, loaders, or modpacks with checksums via `bun tools/pin.ts` (`tools/manifest.toml`).
- Compare only JSONL rows produced by the same job id in `results/`.

## Parity and profiling rules

- Verify parity before claiming any speedup: compare real server traces with `bun tools/parity-diff.ts --golden ...`, and never claim gameplay/modpack readiness from a headless probe without `tools/real-client-test.ts`.
- Prefer pure-Rust game physics/worldgen/AOT paths in `crates/mchyper-*`; do not reach for JVM tooling.
- Profile on `dev-box` with async-profiler `itimer` mode or JFR only for the legacy Java stock baselines (`client-v1`), not for the pure-Rust server.
- Hard-link pack directories (`tools/lib/proc.ts` `linkTree`), keeping `mods/` and `libraries/` real files so NeoForge mixin configs load cleanly.
