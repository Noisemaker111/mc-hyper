---
name: mc-bench
description: Runs preflighted Minecraft benchmarks, profiles, parity checks, and quiet A/B jobs for the pure-Blood server and stock baselines.
---

# MC Hyper benchmark and proof workflow

Use this when running Blood checks/benchmarks, verifying real 1:1 parity on real worlds/JARs, or running quiet stock timing jobs. The active server stack is **100% pure Blood (`v0.0.19`)** (`blood-anvil/`, `blood-server/`, `blood-jvm/`, `blood-mod-aot/`), paired with `mc-client-hyper/blood-client/`. The old Rust server (`crates/mchyper-*`), Horizon Rust fork, and Java `agent/` are stopped / reference-only.

## Pick the right tier

- Active pure-Blood workspace gate (on `dev-box`):
  - `blood check --all-errors`
  - `BLOOD_RT_SCRUB=1 blood test --release`
  - `blood lint blood-anvil/*.blood blood-anvil/bench/*.blood blood-server/mc-world/*.blood blood-server/mc-tick/*.blood blood-server/mc-proto/*.blood blood-server/app/*.blood`
- Real `.mca` Anvil/NBT benchmark (Vanilla 1.21.1 & Modded ATM10 `r.0.0.mca`): `blood build anvil_bench.main -o ./bench-anvil && BLOOD_RT_SCRUB=1 BLOOD_THREADS=8 ./bench-anvil`.
- Real unmodified Mojang/mod JAR bytecode proof (`blood-jvm/`): `cd blood-jvm && blood check --all-errors && BLOOD_RT_SCRUB=1 blood test --release && blood build -o ./blood-jvm && ./blood-jvm mc-proof <extracted_server.jar> <server.jar>`.
- Fast Bun tool checks (`<1s` on Windows or Linux): `bun run test:fast` (lint, map finders, profile, density summary, status, tool unit checks).
- Live protocol-bot probes against `mchyper-blood` (partial wire/persistence check, **not** stock desktop-client proof): `bun tools/client-probe.ts --host 127.0.0.1 --port 25565 --mode play --protocol 767 --test-move`, `bun blood-server/test_world_persistence_live.ts`, `bun blood-server/test_multiplayer_live.ts`.
- Real unmodified desktop-client proof: `bun tools/real-client-test.ts --client-dir <dir> --spawn-server <server-bin> --pack <pack-dir> --world <world-dir>` (exits 0 only on a clean client-side play entry that holds with no disconnect or exception).
- Quiet timed stock baseline jobs (receipts in `results/`): run via `compute --need quiet,cpu:16g -- tools/job.sh <recipe>`; list recipes with `bun tools/job.ts --list`.

## Adding inputs or recipes

- Add new timed or CI jobs as committed recipes in `tools/jobs.ts` and invoke via `tools/job.sh <recipe>`; preflight checks every step before acquiring locks or downloading (exit `2` on missing requirements).
- Pin new game jars, JDKs, loaders, or modpacks with checksums via `bun tools/pin.ts` (`tools/manifest.toml`).
- Compare only JSONL rows produced by the same job id in `results/`.

## Real 1:1 parity and profiling rules

- Name the exact real Vanilla 1.21.1 / Modded ATM10 `.mca` world, real Mojang server/`client.jar`, or real Fabric/NeoForge mod JAR used in every benchmark and scoreboard entry. Never count synthetic toy mob/island benchmarks or headless protocol-bot runs as playable modpack parity.
- Verify behavioral parity against stock HotSpot on the same real world or JAR before claiming any speedup.
- Hard-link pack directories (`tools/lib/proc.ts` `linkTree`), keeping `mods/` and `libraries/` real files so NeoForge mixin configs load cleanly.
- Do not add features to stopped `crates/mchyper-*`; only run `bun tools/native-check.ts` when auditing legacy reference tools.
