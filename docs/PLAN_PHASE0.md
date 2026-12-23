# Phase 0: Archived Legacy Rust Rewrite Plan (Stopped / Reference-Only)

> **Archived / stopped.** MC Hyper's active stack is **pure Blood (`v0.0.19`)** (`blood-anvil/`, `blood-server/`, `blood-jvm/`, `blood-mod-aot/`). The Rust workspace (`crates/`) described below is stopped and reference-only—do not add features to it. See [README.md](../README.md) and [PLAN_SCALABLE_SUBSTRATE.md](PLAN_SCALABLE_SUBSTRATE.md) for the active architecture.

Synthesized from OpenARK (`33.4 GB -> 4.3 GB` RAM, `24.8 min -> 38.8 s` boot, `28/28` `$0` Ember wins), Tokens & Context (49.7B-token fleet forensics), and 2026 frontier Rust crates (`cranelift-object`/`cranelift-jit`, `ristretto_classfile`/`cafebabe`, `tree-sitter-java`, `tokio`, `simdnbt`, `libdeflate`).

## Core Principle

Build the micro-to-macro verification, extraction, and parallel landing harness FIRST so the Rust server + MMT AOT compiler rewrite executes in clean parallel `$0` Ember worktree waves with `<2s` inner feedback loops and zero hand-patching.

## Target Rust Workspace DAG (`crates/`)

All crates compile with `[workspace.lints.rust] warnings = "deny"`, `clippy::all = "deny"`, and 1-entry-per-line alphabetical `mod` / dispatch lists so parallel worktrees merge with zero conflicts:

- `crates/mchyper-core`: shared math, coords, block/item/entity IDs, version-agnostic registry & NBT (`simdnbt`) contracts, deterministic RNG.
- `crates/mchyper-proto`: auto-generated multi-version Minecraft wire protocol codecs (`gen_layouts` from Mojang/data artifacts) + `libdeflate` framing + zero-copy packet cursor + headless loopback test client.
- `crates/mchyper-world`: flat SoA chunk/section storage, Anvil `.mca` read/write, spatial entity/block grids, lighting, terrain noise, deterministic parallel region scheduler.
- `crates/mchyper-ir`: unified typed MMT SSA IR fed by BOTH `.jar` bytecode (`ristretto_classfile` / `cafebabe`) AND `.java` source (`tree-sitter-java`), plus Server Map optimization passes (`F1`–`F4`).
- `crates/mchyper-mmt`: version + mod-loader abstraction layer (Forge/NeoForge/Fabric 1.7.10–26.x mappings, Mixin weaver, Server Map loader keyed by artifact SHA-256 + `shapeHash`).
- `crates/mchyper-aot`: Cranelift (`cranelift-object` / `cranelift-jit`) pure-Rust native codegen lowering `mchyper-ir` to native functions with zero JVM dependency.
- `crates/mchyper-jvmrt`: pure-Rust zero-JVM runtime library (object heap, arrays, strings, collections with native indexed lists, reflection metadata, Minecraft API thunks backed directly by `mchyper-world`).
- `crates/mchyper-server`: standalone pure-Rust `mchyper-server` binary combining `proto`, `world`, `mmt`, `aot`, and `jvmrt`.
- `native/mchyper` & `native/mchyper-net`: existing proven AVX2/libdeflate/io_uring kernels (reused directly by `mchyper-proto` and `mchyper-world`).

## Phase 0 Perpetual Toolshed (Build FIRST — 4 Parallel `$0` Ember Worktrees)

Every tool outputs `<=2 KB` compact stdout + `--json`, enforces closed flags, writes verbose logs to `.runs/`, and includes `*.test.ts`:

1. **Wave 0A (`tools/cargo-sift.ts` + `tools/crate-shovel.ts`):**
   - `cargo-sift.ts`: wraps `cargo check|test|clippy --message-format=json`, emits `<=8` deduplicated root compiler errors (`file:line`, code, 1-line span, total count), writes full stderr to `.runs/last-build.log`.
   - `crate-shovel.ts`: `<0.3s` `cargo metadata` workspace DAG + disjoint `OWNED FILES` / `DO NOT EDIT` conflict checker for parallel worktrees.
2. **Wave 0B (`tools/mod-scoop.ts` + `tools/aot-bucket.ts`):**
   - `mod-scoop.ts`: `<0.5s` compact `.jar` / `.java` inspector emitting normalized bytecode/AST slice, Mixin targets, loader metadata, vanilla/JDK refs, and matching Server Map rows (`<=2 KB`).
   - `aot-bucket.ts`: tiered AOT/MMT corpus runner (`tier0-micro` `<2s` synthetic `.jar`+`.java` fixtures -> `tier1-core` real mods `<15s` -> `tier2-pack` ATM10 via `compute`) with anti-Goodharting stub/todo detector and 1-line-per-mod regression table.
3. **Wave 0C (`tools/parity-diff.ts` + `fixtures/golden/` contract):**
   - `parity-diff.ts`: `<1s` first-divergence bucket comparing Rust server / AOT traces against read-only captured stock golden traces (`<=1 KB` output naming ONLY the first diverging tick/packet/field delta + owning crate), plus a pre-merge anti-Goodharting guard refusing commits that modify both implementation and read-only `fixtures/golden/`.
4. **Wave 0D (`tools/native-check.ts` + `tools/land.ts` + `crates/` workspace skeleton):**
   - `native-check.ts`: single batched gate running Rust workspace `check`/`test`/`clippy -D warnings`, `bun test`, and hygiene checks locally or in ONE `compute` shot (zero serial remote thrash).
   - `land.ts`: OpenARK-style `ready` / `land --queue <sha>...` batch merger with append-hot hygiene checks and automatic worktree cleanup.
   - Clean Cargo workspace skeleton (`Cargo.toml` with `[workspace.lints.rust] warnings = "deny"` and minimal typed `crates/*` shells so `cargo-sift`, `crate-shovel`, and `native-check` run against real Rust crates on Day 0).

## 4-Rung Micro-to-Macro Verification Ladder

- **Rung 0 (`<2s`, inner edit loop):** `cargo-sift` on single crate + `0.03s` 10k-step seeded property fuzzers.
- **Rung 1 (`<10s`, golden & headless E2E):** `parity-diff --golden` + `<2s` headless loopback wire client + `aot-bucket --tier 0` (`.jar` & `.java` micro fixtures). Zero JVM boot.
- **Rung 2 (`<45s`, real artifacts & adversarial audit):** Real Anvil `.mca` region/save auditor (hydrate -> tick -> flush -> byte-identical re-parse) + `aot-bucket --tier 1` + separate read-only `$0` Ember A/B/C static audit grading every packet/thunk.
- **Rung 3 (stage barrier, off-PC via `compute`):** Live Stock-vs-Rust twin-server parity (with mandatory `--freeze-mobs` negative control), real client connect, and quiet `p50`/`p95` 10× perf proof.

## Post-Phase-0 Execution Waves

- **Phase 1 (Ground-Truth Extractors & Codegen):** Automated Mojang/loader data & wire layout generator (`gen_layouts`), vanilla source/symbol index (`index.tsv`), real Anvil `.mca` save auditor, and `<2s` headless wire client.
- **Phase 2 (Pure-Rust Server Core):** Parallel `$0` Ember waves on `mchyper-proto` (1.21.1 + 1.7.10 codecs), `mchyper-world` (SoA chunks, lighting, spatial grids, parallel regions), and `mchyper-server` (real client login, chunk streaming, world save round-trip, `10×` baseline).
- **Phase 3 (Pure-Rust MMT + Server Map + Cranelift AOT):** `.jar` bytecode + `.java` source frontends -> `mchyper-ir` -> Server Map `F1`–`F4` IR passes -> `mchyper-aot` (Cranelift) + `mchyper-jvmrt` thunks -> `tier0` -> `tier1` real mods -> ATM10 scale.
