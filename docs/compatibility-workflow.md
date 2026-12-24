# Building compatibility across packs

The deliverable is an unchanged Java Edition installation (real `.mca` world, real Mojang server/`client.jar`, real Fabric/NeoForge mod JARs) that opens, joins, and recovers its world. Use an actual player action to decide what to measure. Implement the shared behavior that explains the failure. A mod name belongs in evidence and test inputs, never in execution rules.

> **Active stack note:** All active server, mod-execution, and client development is in **pure Blood (`v0.0.19`)** (`blood-anvil/`, `blood-server/`, `blood-jvm/`, `blood-mod-aot/`, and `mc-client-hyper/blood-client-runtime/`; `blood-client/` is a frozen legacy prototype), with MMT (`modding-accelerator`) as the shared oracle hub. The evidence principles in this guide apply directly to the pure-Blood stack; the `cargo` / `mchyper-server` / Horizon commands in the lower sections document the **stopped legacy Rust reference tooling** (`crates/`) and MMT oracle checks. Do not add features to `crates/`.

## What counts as evidence

| Question | Evidence to keep | Common error |
| --- | --- | --- |
| Which classes are selected? | Loader descriptors, side, dependency constraints, selected nested jars, transformations, exact class bytes | Guessing from a folder, filename, package, mod ID or a match in a different build |
| What is referenced? | Owner, name, descriptor, call kind, calling archive hash and naming namespace | Treating an API list as a list of working features |
| What does a member mean? | Original implementation and independent Java observations of inputs, return, state, order, identity and exceptions | Lowercasing a field, synthesizing a path or accepting a plausible default |
| Did startup work? | Complete per-entrypoint attempts, initializer errors, writes and skips on unchanged inputs | Combining subsets, dropping previous successes, or calling a changed error a fix |
| Can the player use it? | Real launch, join, actions and observed recovery in both products and stock | Substituting construction, ping, a model or a tick that returned early |

Use explicit unknowns for missing inputs and unresolved behavior. Java reflection, dynamic loading, callbacks, native services, data packs and network state can change the calls a mod makes. A finite set of installed archives gives a reproducible inventory of observed demand. It cannot bound all future mods.

## Work in dependency order

1. **Resolve providers.** Verify the game version, mappings, loader build, side, JDK, ordered libraries, archives, configuration, MMT revision and data fingerprints. Capture a read-only input index. Run the original loader selector when multiple versions or nested providers compete. Compare transformed bytes before diagnosing a missing member. Preserve conflicting or absent providers as explicit failures.
2. **Link and execute.** Match descriptors, inheritance and actual receiver storage. Run original JVM bytecode through the interpreter. Lower proven instruction and control-flow patterns in the compiler. Decide fallback before entering a frame. Preserve earlier writes, exceptions, callbacks and initialization order. Never retry a partially executed method through another path.
3. **Supply external behavior.** For repeated immutable data, generate the complete supported family from a pinned MMT Java capture. Check the exact registry, values, aliases and identity through a second lookup. For mutable services, define ownership, lifetime, isolation and failure rules once. Compare an independent caller, an invalid input and a changed provider. Keep game and loader builds separate.
4. **Integrate the session.** Verify lifecycle events, ordered registrations, ID assignment and handshake before exercising assets, rendering, simulation and inventory. Require a state change and a visible result. Exercise remove, replacement, missing provider and throwing initialization. Then restart and reconnect using a disposable save. Reopen a copy with the original Java installation and compare the world and inventory.

When a stage fails, trace the earliest divergence that explains it. A failed initializer may be recorded after another one that it triggered. A common exception may have several causes. Keep the exact observations until a discriminating test proves which callers share the same prerequisite.

## Repository checks

### Landing a shim-family slice

Family owners land their own small slices with `door` from a clean branch. After each landing, door.json's after runs `bun tools/land-slice.ts --after` on this PC (it reads the local pack): it builds the server, runs the reference ratchet and the six-mod construct gate against the last landed receipts, then regenerates the scoreboard headline, `tools/reference-baseline.json` and a `docs/throughput.tsv` row and lands them as a `records:` commit with one `door` run. A failure, or a gate outcome that changed, becomes a GitHub issue; once a changed outcome is judged faithful, `bun tools/land-slice.ts --accept-gate-change "what it exposed"` makes it the new baseline. Never edit those three records by hand.


- `bun tools/reference-coverage.ts --check` keeps the scoreboard headline from sliding: original-bytecode coverage, hand-written shims and open invented semantics against `tools/reference-baseline.json`.
- The same command links every shim to the original it replaces. It resolves each registered `(owner, name, descriptor)` against the pinned inputs with JVMS member lookup. The inputs are the loader's patched game classes, the game jar, the loader libraries and the JDK 21 jmods. Each shim is then resolved, signature-blind or owner missing. Signature-blind means the class exists but no original member has that name and descriptor. The check fails when unresolved method or static-field shims rise. A new shim must name a real member. Fix the key or delete the shim; don't raise the baseline. `--list-unresolved` prints every unresolved key with its registering line and any same-name original. Native-boundary method shims each need a real-Java oracle check, recorded in `docs/shim-oracle.tsv`. The check fails when one has no row. `--write-oracle-map` regenerates the file and keeps each row's status. Set status to `verified <receipt>` only after `bun tools/mmt-oracle.ts check` has compared that member on JDK 21. Those rows count as oracle-verified.
- `bun tools/status.ts` shows branch sync, worktrees, unmerged branches, maps and receipts. `bun tools/native-check.ts` runs build, unit tests and clippy (`--clippy` for warnings as errors). `bun tools/job.ts smoke` checks the tools themselves.
- `bun tools/parity-diff.ts` runs the golden parity diff and guard over `fixtures/golden/`.
- Gameplay or modpack readiness needs a real unmodified desktop client: `bun tools/real-client-test.ts --help`. A headless probe alone never counts.
- `hyper-v1` is trunk for the Rust server; `client-v1` is the separate client rendering benchmark branch (`PERF.md`).

## Ordinary launch loop

Build launch experiments with `cargo build -p mchyper-server --profile iterate` (release optimization without fat LTO, seconds per rebuild) and keep `--release` for shipped binaries and stock timing comparisons. Every `--serve --pack` launch prints `session phase:` lines for discovery, inspection, AOT, content registry, session setup, jar loading, constructors and the initializer sweep. Set `MCHYPER_TRACE_BLOCK_STATES=1` for each constructor's outcome and milliseconds. Check a NeoForge selection against a stock log with `bun tools/neoforge-discovery.ts SERVER --stock-log logs/debug.log`.

Keep inner-loop checks under about two minutes; a slower check is a performance bug to profile, not a reason to raise a timeout. Full-pack launches are acceptance runs.

- `MCHYPER_CONSTRUCT_ONLY=id1,id2` constructs only those mods and their predecessors in stock order, skips block materialization and exits once receipts are written (about 30 s on ATM10, mostly jar loading).
- `MCHYPER_PROFILE_METHODS=N` prints the top N methods by self time after each constructor that takes at least 1 s.
- `MCHYPER_MATERIALIZE_SAMPLE=N` with construct-only materializes the first N registered block suppliers and prints the slowest.
- `bun tools/construction-diff.ts BEFORE.tsv AFTER.tsv` compares two receipts per entrypoint and exits 3 on any outcome change.
- `tools/construct-gate.sh OUT [BASELINE.tsv]` runs the six-mod shim-slice gate (ComputerCraft, Jade, Just Dire Things, Cataclysm, AE2, CodeChickenLib) construct-only and diffs it against a baseline; `MCHYPER_GATE_EXE` compares another build under the same load.
- `cargo run --profile iterate -p mchyper-server --example call_overhead -- CALLS PADDING` measures per-call interpreter cost in seconds.

## Repeatable work queue

Use the [scoreboard](../scoreboard.md) to pick work that advances a player outcome. Keep packs and original saves read-only. Reserve a desktop, build directory, checkout and writable save for one writer each.

1. Index each unchanged installation once with `bun tools/api-demand.ts MODS`. After verifying the mapping namespace for both, run `bun tools/pack-reuse.ts MODS_A MODS_B SHARED_NAMESPACE`. This reuses MMT's archive cache and removes byte-identical jars before recomputing the second pack's demand. Its namespace argument records the operator's verified mapping choice. It does not remap names. The report includes references to Java, Minecraft and NeoForge packages, including fields and bootstrap sites. The site counts are static occurrences, never execution frequencies.
2. Establish a complete baseline for each pack using [the constructor plan](constructor-plan.md). Supply the actual libraries and declarations. Never borrow another pack's enum proof, transformed classes or support claim. Use `--local` to reproduce host-specific behavior on the reference OS. Identify skipped entries with `bun tools/constructor-coverage.ts RUN --require-no-unknown`. Save the counts of all archives, attempted jars, calls, returns with initialization errors, clean jars, writes and skipped jars.
3. Run `bun tools/pack-stops.ts RUN_A RUN_B --json`. The report counts each archive hash once per symptom across all runs. The jar IDs in each group follow input run order. It flags binaries with mixed outcomes across environments. Overlapping groups must never be added together. Use `--exact` to print the complete queue, including singletons, without merging overloads. The first count is distinct hashes. The second counts hashes whose only distinct recorded failure across all callers and packs is that event. Different initializer owners and terminal errors stay separate. A shared exception or a single visible stop still needs a trace. In JSON the full queue is `exactStops` and the coarser owner groups remain in `ranked`. Prefer a prerequisite with many independent callers, a reliable reference and a cheap proof. Keep another pack as a transfer test.
4. Run `bun tools/pack-stops.ts RUN_A RUN_B --first --json` to compare the first recorded initializer error per caller, or its terminal error when the receipt has no initializer error. The result includes every failing archive and keeps the terminal result alongside the first initializer error. Different callers in one archive can contribute different first errors. This order gives leads for Java controls. Run `bun tools/pack-stops.ts RUN_A RUN_B --plan` to see how much of the current failure set a group of fixes could cover. Add `--json` for the full per-archive log, exact entrypoints and initializer errors, including skipped archives. Check the proposed batch against the remaining uncovered archives. Group work only when an independent comparison supports the same cause. Integrate affected components and replay the complete populations to detect newly exposed failures.
5. For each baseline, use a focused probe first, then run the complete comparison below. Keep the OS, ordered inputs, execution settings and selection equal within each pair. If a provider or setting changes, record that as a separate experiment. Treat an incomplete run as interrupted. Keep the clean-start gate red while failures remain.

```powershell
bun tools/pack-blockers.ts INDEX --local --compare BASE --same-mode
bun tools/constructor-loop.ts BASE CURRENT --require-no-loss
bun tools/constructor-blockers.ts BASE CURRENT --json
bun tools/constructor-loop.ts CURRENT --require-clean
bun tools/pack-stops.ts CURRENT_A CURRENT_B
```

For multiple packs the following command repeats the same-mode checks in sequence. It verifies the index for every pair before starting. Use the second form on saved results to review progress without a build.

```powershell
bun tools/pack-wave.ts --run --local BASE_A INDEX_A BASE_B INDEX_B
bun tools/pack-wave.ts BASE_A CURRENT_A BASE_B CURRENT_B --require-clean
```

The report stores the two populations, recovered hashes, changed and unchanged failures, regressions, initializer differences and per-caller losses. A hash recovers only when every attempted entrypoint across all its environments is clean. The default gate rejects lost clean starts, lost returns and removed writes, including repeated IDs. Review newly exposed initializer errors even when the original call failed. The clean gate also requires zero failing attempted archives. Skipped archives and untried player actions remain separate.

`pack-wave.ts --run --local` builds the test executable once. It copies the executable into the wave directory, reuses it for both packs and checks every worker receipt against its digest. To retry a local pack with the same executable, pass it to `pack-blockers.ts --local --probe-binary EXE` and compare the completed receipts with `pack-wave.ts`.

To test new providers, use `bun tools/pack-blockers.ts INDEX --compare BASE --local --extend-providers` on an enum-enabled baseline. It checks exact observed signatures against the named game, MMT contracts and verified patch additions. It can run original public static arithmetic methods with primitive arguments when the body has only straight-line numeric operations and the class has no initializer, interfaces, replacement or superclass other than Object. No arithmetic is reconstructed from names. Use the Java and no-loss gates before promoting any selection. For a server installation without a previously selected patch, add `--server-install ROOT` to reproduce the original installer patch and compare class bytes first. Add `--match TEXT` for a focused trial. Use `bun tools/pack-wave.ts --provider-experiment BASE_A EXPERIMENT_A BASE_B EXPERIMENT_B` only for complete runs with additional providers. The combined form is `bun tools/pack-wave.ts --run --local --provider-experiment --server-install BASE_B=ROOT BASE_A INDEX_A BASE_B INDEX_B`. Omit the installation option for a pack with an existing verified patch. Keep this result separate and use the new receipts as the next same-mode baselines only after reviewing all losses.

For a specific dependency found in the verified bytecode, append `--add-support INTERNAL_NAME` once per class to `pack-blockers.ts INDEX --compare BASE --local`. This preserves the baseline and selects the installed patch for that class when present. Add `--match TEXT` for a focused trial. Use the same repeated options on `pack-wave.ts --run --local --provider-experiment` for a full trial across packs that already have their own inputs. Each provider must resolve independently in each game archive. Never expand a package by prefix. Automatic selection with no additions keeps a pack as an unchanged control. The combined experiment requires at least one real addition across the packs and rejects reordered support.

Local runs save a checkpoint after every entrypoint in one archive has completed. After interruption, repeat the same `pack-blockers.ts` command with `--resume-from INCOMPLETE_RUN`. Use the individual constructor run directory printed in the wave log. A new directory receives the results. The replay checks the executable digest, execution mode, input and library manifests, selected callers, declarations, patch and enum controls, provider order and first batch. It ignores unfinished temporary writes and rejects mismatched or corrupt completed files. A changed executable needs a fresh run. Only a finished, verified report can enter the comparison. Keep any other completed pack and compare the saved pairs with `pack-wave.ts`.

For a missing method in a loader-patched enum, run `bun tools/patch-probe.ts CURRENT`. The probe checks both terminal and initializer errors, exact descriptors, enum metadata and an added public instance method in the pinned patch. It excludes already selected classes and the separately transformed enum. Use `--replay INDEX --local` for a focused experiment. This changes the executable providers. Keep the result separate from the full baseline. A missing proof, a different build or an unrelated declaration cannot authorize the substitution.

Any lost return, clean start or registration requires investigation before promotion. Review new initializer errors and writes from partial failures. Re-rank after integration. Do not close a group merely because the first error moved. A valid removal of an invented success still needs an explicit record and a real replacement provider.

## Regenerate, verify and publish

For ordinary stack comparisons and table captures, set `MCHYPER_JDK` to the verified game JDK. Keep a JDK with the Java classfile API on `PATH` for the independent archive scanner. The replay records the version used for the Java reference. Method extraction and predicate trials still use the toolchain on `PATH`.

For stock tables, run `bun tools/mmt-oracle.ts compiled-proof --stacks --capture-tables`. Inspect the generated values and the exact provider before updating server data. Run `bun tools/mmt-oracle.ts compiled-proof --stacks` against the result. The JVM reference, interpreter and native-first replay must agree and reject altered results.

When adopting shared execution changes, refresh the Horizon mirror from the verified server revision. Use `bun tools/mmt-oracle.ts check` for the combined comparison or `bun tools/mmt-oracle.ts dispatch-proof COMPILED_RUN` to replay a selected transcript. Finish with the affected [player acceptance checks](../README.md#player-acceptance) and record the results in the [scoreboard](../scoreboard.md).
