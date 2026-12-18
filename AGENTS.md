# MC Hyper

Pure-Rust, zero-JVM Minecraft server rewritten for mods (10× faster), with a Rust MMT layer abstracting version (1.7.10–26.x) and mod loader while auto-optimizing `.jar` bytecode and `.java` source mods via the pre-proven Server Map.

Read `NORTH_STAR.md` for invariants, `STATE.md` for the live board, `docs/PLAN_PHASE0.md` for the rewrite architecture, and `docs/rejected-fixes.md` before planning. Local workflows: `.agents/skills/server-map/SKILL.md` and `.agents/skills/mc-bench/SKILL.md`.

## Workspace map

- `crates/mchyper-core`: shared coords, IDs, version-agnostic registries, `simdnbt` contracts, deterministic RNG.
- `crates/mchyper-proto`: auto-generated multi-version wire codecs, `libdeflate` framing, headless loopback client.
- `crates/mchyper-world`: flat SoA chunks, Anvil `.mca`, spatial grids, lighting, terrain, parallel regions.
- `crates/mchyper-ir`: unified typed SSA IR from `.jar` bytecode and `.java` source + Server Map optimization passes.
- `crates/mchyper-mmt`: version/loader abstraction, Mixin weaving, Server Map loader (artifact SHA-256 + `shapeHash`).
- `crates/mchyper-aot`: Cranelift pure-Rust AOT/JIT native codegen (zero JVM).
- `crates/mchyper-jvmrt`: pure-Rust runtime (heap, collections, reflection, Minecraft API thunks over `mchyper-world`).
- `crates/mchyper-server`: standalone pure-Rust modded Minecraft server binary.
- `native/*`: existing proven AVX2/libdeflate/io_uring kernels (`mchyper`, `mchyper-net`).
- `tools/`: `<1s` `$0` Perpetual Toolshed (`status.ts`, `cargo-sift.ts`, `crate-shovel.ts`, `mod-scoop.ts`, `parity-diff.ts`, `aot-bucket.ts`, `native-check.ts`, `land.ts`, `map/`, `base/`, `bench.ts`, `oracle.ts`).
- `map/`, `fixtures/golden/`, `results/`: Server Map JSONL corpuses, read-only stock golden traces, benchmark receipts.
- `agent/`: archived Java add-on reference & parity baseline (not the target runtime).

## Perpetual Toolshed & 4-Rung Verification Ladder

Run `<1s` tools before raw logs or greps; keep stdout `<=2 KB` and dump raw logs to `.runs/`:

- Cockpit: `bun tools/status.ts`
- Rung 0 (`<2s`): `bun tools/cargo-sift.ts check|test|clippy [crate]` and `bun run test:fast`
- Rung 1 (`<10s`): `bun tools/parity-diff.ts --golden ...`, `bun tools/aot-bucket.ts --tier 0`, headless wire client E2E
- Rung 2 (`<45s`): `bun tools/native-check.ts`, `bun tools/mod-scoop.ts <jar|java>`, real `.mca` save audit, `aot-bucket --tier 1`
- Rung 3 (stage barrier, off-PC): `compute --need quiet,cpu:16g -- tools/job.sh <recipe>`

## Orchestration & code hygiene

- Lead stays hands-on. For parallel work, use as many (or as few) chunky disjoint vertical tracks as the work genuinely calls for (no arbitrary worker-count cap, and no artificial wave/phase choreography), routed through `muse/muse-ember-1.1` or `openrouter/~deepseek/deepseek-flash-latest` on `opencode`. Use concise inline prompts naming exact owned files/scopes and proof commands; no disk briefs or pre-wave ceremony. Check disjoint scopes with `tools/crate-shovel.ts` when tracks could overlap, and land batches with `tools/land.ts`.
- After landing, clean up: run `bun tools/land.ts prune-worktrees --apply` (dry-run first if unsure).
- Trunk is `hyper-v1` (GitHub default; every new thread and worktree starts from `origin/hyper-v1`). Land verified commits by fast-forwarding `hyper-v1` and `git push origin hyper-v1` in the same step — unpushed landings are invisible to the next thread. `client-v1` is the separate client rendering benchmark branch (`PERF.md`), not the server runtime; `t3/continue-unfinished-work` is retired.
- Real desktop client proof (`tools/real-client-test.ts`, plus `--pack`/`--world` pass-through) is required before claiming gameplay or modpack readiness; headless probes alone do not count.
- Keep `lib.rs` `pub mod` lists and dispatch tables alphabetical, 1 entry per line so parallel worktrees merge cleanly.
- Structural matching only: finders, fix families, and IR passes inspect bytecode/IR/JDK contracts only (`tools/lib/map.test.ts` fails on any mod or game name).
- Anti-Goodharting: `fixtures/golden/` and `tools/parity-diff.ts` are Lead-owned and read-only to workers; `tools/land.ts` enforces the golden guard on `ready` and `queue`. Every packet/opcode/thunk test must assert non-zero input -> state mutation -> output/save round-trip (zero count-only stub gates).
- Hard-link server folders (`linkTree`) for stock baseline capture; never touch live ARK servers on `dev-box` (ports `7777-7799`, `7877-7878`, `8080`, `8790`, `27015-27035`, `27115`, `27120`).
- Zero Calcite (AGPL-3.0) source or data in this repo.
- In replies to Jon, explain ideas and architecture in plain English and call `mc-hyper` MC Hyper (keep "agent" for AI agents).
