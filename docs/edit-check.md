# Feedback while editing MC Hyper

## Active pure-Blood (`v0.0.19`) loop on the Linux build host

For active work in `blood-anvil/`, `blood-server/`, `blood-jvm/`, or `blood-mod-aot/`, run Blood's native checks directly:

```sh
blood check --all-errors
BLOOD_RT_SCRUB=1 blood test --release
blood lint <changed-files.blood>
```

## Legacy Rust & Bun tool monitor (`edit-check`)

The commands below inspect existing evidence and check Bun tool scripts (plus the stopped legacy Rust `crates/` reference if touched). Run these from the server checkout without starting the game.

```powershell
bun run inspect-code tools/pack-blockers.ts:1-12 'tools/lib/constructor-results.ts::platformErrors('
bun run inspect-code --run RUN '@game/net.minecraft.world.level.block.entity.BlockEntity::boolean hasLevel(' '@log4j-api/org.apache.logging.log4j.util.ServiceLoaderUtil::callServiceLoader('
bun run edit-check --logs LOG_A LOG_B
bun run edit-check --logs --require-real NETWORK_LOG
bun tools/constructor-loop.ts RUN
bun tools/constructor-loop.ts RUN --require-clean
bun tools/constructor-loop.ts BASE FULL --require-no-loss
```

Replace uppercase paths with the actual files and directories. The inspector accepts up to 12 requests, reads each source once and limits each window to 80 lines. Use `--context 0` for matching lines alone. Java sources use `@jdk`, `@game` or a unique library filename prefix. The tool verifies the selected archives against the receipt and uses the installed javap with the recorded system modules. It reports every missing match and fails the batch if any request failed.

Log inspection reads captured test output. It flags cancelled runs, reported tool errors, incomplete block initialization, supplier failures and failed callbacks. Missing launcher status stays unknown. With `--require-real`, each supplied log must include successful direct callbacks and live server ticks from a real jar, plus complete layout initialization. Use Cargo's `--show-output` or `--nocapture` so successful tests retain their diagnostics. A returned callback alone does not establish a gameplay effect.

The monitor fingerprints files before subscribing, then checks again after subscription. Unchanged content cannot queue a new build. A reported stack overflow or interruption keeps any earlier failed test names and stops automatic retries.

Run `bun run edit-check --watch` from the server checkout. The monitor uses Node for filesystem notifications, Bun for checks and Rust's formatter for parsing. It runs source checks at startup and queues tests after a relevant save. Keep one monitor per checkout. Use `bun run edit-check --status` to read the current result and `bun run edit-check --stop` to stop it. Restart after changing the monitor itself.

For a single check, pass the files you changed. For example, `bun run edit-check crates/mchyper-jvmrt/src/mod_shims.rs` checks the Java runtime library. Add `--lint-only` to skip execution. With no files the one-shot command checks the runtime library.

## What a save checks

- The first result checks literal class IDs and JVM method descriptors. Duplicate literal method registrations are warnings because registration can be conditional. Dynamically constructed descriptors need executable tests.
- Rust edits run through a syntax check and the affected crate's enabled library tests. Editing an integration test also selects its test target. Root Cargo manifest and lock changes select the workspace's MC Hyper libraries.
- Edits confined to the constructor, inspector and edit monitor tools run their local Bun tests and tool lint. Other tool edits run the full fast suite and any edited tests outside it. Compute handles placement for those jobs when available. Run `bun run test:fast` before landing to include Git, worktree and synthetic server tests.
- Saves supersede older results. Only one test job runs at a time in this monitor. A newer save retains the previous pending files until the combined checks pass.

## Interpreting results

Read `.runs/edit-check-watch/latest.json` and the numbered job logs beside it. One-shot results live under `.runs/edit-check/`. Check the timestamp, file list and live process before using a result. A test failure triggers one independent rerun of the same command if the watched files are unchanged. A changed failure set or a passing second run is marked inconsistent. Preserve both logs before the next edit. This flags a discrepancy without deciding whether scheduling, machine differences or nondeterminism caused it.

Compiler errors, infrastructure failures and empty suites require investigation. They cannot pass by retry. The monitor leaves ignored Java comparisons, broad pack runs, downstream applications and desktop acceptance to their own checks. For a shared change, finish with [the comparison workflow](api-parity.md) and the relevant [player test](../README.md#player-acceptance).

Rehearsal line.
