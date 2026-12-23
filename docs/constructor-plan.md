# Removing shared startup blockers (Legacy Rust Reference)

> **Reference-only (stopped Rust server):** The `pack-blockers.ts` / `constructor-loop.ts` commands below drove constructor triage on the stopped Rust server (`crates/mchyper-jvmrt`). Active zero-JVM mod execution lives in **pure Blood (`v0.0.19`)** (`blood-jvm/` and `blood-mod-aot/`); consult this file only for historical failure rankings and evidence discipline.

The player test is an existing installation that can join, craft, place a registered block, restart, reconnect and reopen in stock with the same inventory, position and block state. Use disposable copies. Isolated constructor results decide where to work. Only the player test establishes compatibility.

Start with the [cross-pack workflow](compatibility-workflow.md). The saved groups below reproduce an earlier comparison. Recompute current failures from complete receipts before assigning work. Pass `--local` to `pack-blockers.ts` to keep a Windows reference on the same host when testing platform behavior.

## Reproduce the historical 228-jar comparison

Keep the original assignments even if a failure changes. The 456 attempted jars in constructors-rQTLUI split into 228 clean controls, 161 jars in the first four groups and 67 in the next four. A jar's first terminal failure takes precedence over initializer errors. All its entrypoints stay together. Group names describe the symptom used for scheduling. Use bytecode and independent Java calls to identify the underlying cause.

```powershell
$base = ".runs/constructors-rQTLUI"
$index = ".runs/demand-c2Bd90"
$one = @("--lane","runtime","--lane","registries","--lane","files","--lane","exceptions")
$two = @("--lane","game","--lane","properties","--lane","providers","--lane","initializers")
bun tools/pack-blockers.ts $index --compare $base --same-mode @one
bun tools/constructor-lanes.ts $base FIRST_RESULT @one
bun tools/pack-blockers.ts $index --compare $base --same-mode @two
bun tools/constructor-lanes.ts $base SECOND_RESULT @two
bun tools/pack-blockers.ts $index --compare $base --same-mode --first-batch runtime --first-batch registries --first-batch files --first-batch exceptions
bun tools/constructor-lanes.ts $base FULL_RESULT
bun tools/constructor-loop.ts $base FULL_RESULT --require-no-loss
bun tools/constructor-loop.ts FULL_RESULT --require-clean
```

Replace the result placeholders with the corresponding evidence directories. Check each exit code before continuing. Focused comparisons reject missing, additional or reordered callers and settings changes. A complete run with `--first-batch` drains the selected groups before starting the remainder and controls. Inspect both batch completion counts and the worker receipt. The last two checks answer different questions. Prior successes can survive while many constructors still fail.

## Pick the next group from a completed run

Start with `bun tools/constructor-loop.ts RUN`. The report groups normally returning callers by their first recorded initializer failure. Subsequent errors can overlap and their order alone cannot establish causation. The printed selection command includes other callers that experienced the same error. New captures pin the raw attempts and initializer events. Older captures allow checks against the saved totals and available groupings only.

A focused replay inherits the saved interpreter, enum transformation and support classes by default. Use `--reset-mode` to start with declarations only or specify the new execution flags for a deliberate experiment. Use `--compare RUN --same-mode` for a complete rerun with the saved settings. A change in execution settings limits attribution.

Evidence collection can complete with findings. Use `bun tools/constructor-loop.ts RUN --require-clean` to reject subsets, empty runs, thrown errors and returns with initializer errors. This covers attempted entries only. Use `bun tools/constructor-loop.ts BASE FULL --require-no-loss` to reject any lost return, clean start or registration in the full comparison. Later focused checks cannot clear a loss in the full run.

Run from the server checkout. Use the same demand index and full baseline for each candidate. The saved December 19 sample uses `.runs/demand-c2Bd90` and `.runs/constructors-hHWUQJ`. It predates the compiler branch-merge and loading-context fixes. Replace the baseline after measuring those changes on the same inputs.

```powershell
bun tools/pack-blockers.ts .runs/demand-c2Bd90 --compare .runs/constructors-hHWUQJ --plan --enums --match 'Registry.getHolder(' --match 'cannot open writable channels' --match 'ScopedMemoryAccess.getShortUnaligned' --match 'log4j/Logger.getName(' --match 'AccessController.getProtectionDomain('
```

Keep the flags for the group being investigated and omit `--plan` for its isolated replay. A missing selector is an error. Rebuild the selection from a complete run when the evidence changes. Never use a focused run as the new population.

The baseline covers 447/494 jars and 471/562 candidate entries. Of the other entries, 81/562 were filtered and 10/562 had unsupported constructors. Track those separately. Every attempted constructor returned without a recorded initializer error in 188/447 jars. The six groups above touch 88/447 jars. Only 41/236 failing jars stopped directly at a selected error. Another 25/236 failed elsewhere after a selected initializer error. Those 88 jars are an investigation set, not an estimate of recoveries.

## Work order and decisions

1. **Enum identity and enumeration.** The pinned game declares exact enum members behind 25/236 terminal failures and one initializer-only match. Start with two independent owners and an enum with constructor fields or overridden behavior. Compare Java identity, declaration order, name, ordinal, repeated reads and a mutated copy of the values array. An ordinary static field of the same type, a missing constant and a throwing initializer must stay distinguishable. Keep the reflection index non-executable. If original construction needs a provider, resolve it before claiming a working enum. Avoid a list of game constants.
2. **Registry binding and block persistence.** Lookup appears in 4/236 terminal failures and 7/447 jars with an initialization error. Test the original registry before registration, after binding, with a key from another registry and after freezing. Check holder identity and value through both lookup routes. Separately verify that intrusive creation is supported for the registry in question and rejected for an ordinary registry. Replay the seven-jar test, retaining the exact five pipe layouts and exposing the failed fluid supplier. Previously 110/111 captured suppliers produced layouts among 143 registered blocks. A failed definition must stay out of the network payload.
3. **Configuration and binary reads.** Writable channels stop 7/236 failing jars. Compare create, write, seek, truncate, close, reopen, duplicate creation and access errors inside the isolated filesystem. Byte-buffer reads stop 5/236. Compare both byte orders, nonzero array offsets, signed values, position changes and underflow against the same JDK. Keep real pack directories read-only.
4. **Logging and Java startup.** Logger naming and protection-domain failures appear in 41/447 and 45/447 jars respectively, with overlap. Recheck after the compiler fix. Trace the first failing lookup through real service discovery and method handles, with an absent provider and a throwing callback. Require correct names, caller identity and exception behavior. Rerank if the first divergence moves.
5. **Recheck coverage.** Separate client-only entries from unsupported server injection using loader metadata. Investigate the 47/494 jars with no constructor attempt before changing the denominator. Some libraries have no entrypoint. Verify their behavior through dependent callers.

## Gates for every batch

* Compare the original Java calls, Rust interpreter and native-first path with the same pinned inputs and a failing control. Put reusable reference probes in MMT. Never retry a frame that already mutated state.
* Compare the same caller identities. Inspect every loss of a clean return, initializer transition and changed registration. An error that moves later is a separate outcome. For conditional writes, run with the provider present and absent. The saved comparison includes a recipe serializer guarded by an optional provider. Use the ordered MMT transcript to detect duplicate events that the normalized registration snapshot cannot show.
* After a batch, run all selected entries once, including prior successes. Report clean returns out of attempted constructors, jars with every attempt clean out of tested jars, and total archive coverage. Keep the complete run as the next reference only after reviewing regressions.
* Verify matching MMT fingerprints, real registry payloads and save round-trips. Confirm the registered change through desktop play and stock recovery before making any drop-in or performance claim.

## Test a loader-patched game archive

Use a completed enum run with the MMT transformation receipt for this exact installation. Run `bun tools/pack-blockers.ts INDEX --compare BASE --extend-missing --patched-game JAR --match "class not found: net/minecraft/"` for the first focused experiment. Omit the match to check all entries. Use the same base without the two execution changes and with `--same-mode` to separate code changes from additional inputs.

* `--extend-missing` adds one set of direct missing class owners from the full baseline. Each owner must exist under its exact internal name in the pinned named game. A missing method or field does not activate an entire class.
* `--patched-game` takes the jar whose SHA-256 is pinned in the MMT enum receipt. Selected support classes present in that archive use its bytecode. Others still come from the mapped game. Transformed enum bytes remain separate. This tests a client patch as a diagnostic input. Never infer server distribution parity from this result.
* A saved comparison carries the exact patched owner list and path into subsequent focused replays. Changing the jar fails before execution. Review moved failures, initializer transitions and removed writes even when the number of returns increases.
* Windows uses Python 3 to limit the constructor job to 6 GiB committed memory. On abort, inspect `active-*.tsv` in the evidence directory. These identify unfinished callers only. Never use an incomplete directory as a baseline.

## Parallel replay

Run `bun tools/constructor-lanes.ts BASE` or add `--json` for exact archive IDs. A jar with more than one attempted entrypoint belongs to one group based on the first terminal error in manifest order. Jars with only initializer errors form their own group. Clean jars are regression controls. The labels are for scheduling, not diagnoses. Retain every underlying event in the constructor run.

Use `bun tools/pack-blockers.ts INDEX --compare BASE --lane files` to exercise all selected entries in the matching jars. Each entrypoint gets fresh runtime state. For the integrated result use `--same-mode` without a lane. The shared immutable archive index feeds up to four workers. One worker handles every entrypoint for each jar and the coordinator restores manifest order. The worker receipt records jar, worker and selected entry count, including filtered companions.

Run `bun tools/constructor-lanes.ts BASE CURRENT` to compare unchanged populations and flag losses. Always run `bun tools/constructor-loop.ts BASE CURRENT --require-no-loss` as well. A missing return, newly dirty startup or lost registration blocks promotion. Do not combine focused runs to infer a full pass.

The automatic missing-class experiment consults the demand index's static field registrations and leaves their owners with the current provider. On the 456-jar baseline, replacing a sound class while its dependency was missing cost four clean starts and 712 recorded writes across nine jars. Excluding that provider retained all earlier starts and writes while preserving two additional clean callers. Index metadata can age, so inspect the current registrations before deliberately overriding a provider.
