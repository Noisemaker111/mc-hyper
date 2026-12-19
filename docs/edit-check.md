# Feedback while editing MC Hyper

Run `bun run edit-check --watch` from the server checkout. The monitor uses Node for filesystem notifications, Bun for checks and Rust's formatter for parsing. It runs source checks at startup and queues tests after a relevant save. Keep one monitor per checkout. Use `bun run edit-check --status` to read the current result and `bun run edit-check --stop` to stop it. Restart after changing the monitor itself.

For a single check, pass the files you changed. For example, `bun run edit-check crates/mchyper-jvmrt/src/mod_shims.rs` checks the Java runtime library. Add `--lint-only` to skip execution. With no files the one-shot command checks the runtime library.

## What a save checks

- The first result checks literal class IDs and JVM method descriptors. Duplicate literal method registrations are warnings because registration can be conditional. Dynamically constructed descriptors need executable tests.
- Rust edits run through a syntax check and the affected crate's enabled library tests. Editing an integration test also selects its test target. Root Cargo manifest and lock changes select the workspace's MC Hyper libraries.
- Tool edits run the fast Bun suite and any edited test files outside it. Compute handles placement when available. A changed source file can require recompilation.
- Saves supersede older results. Only one test job runs at a time in this monitor. A newer save retains the previous pending files until the combined checks pass.

## Interpreting results

Read `.runs/edit-check-watch/latest.json` and the numbered job logs beside it. One-shot results live under `.runs/edit-check/`. Check the timestamp, file list and live process before using a result. A test failure triggers one independent rerun of the same command if the watched files are unchanged. A changed failure set or a passing second run is marked inconsistent. Preserve both logs before the next edit. This flags a discrepancy without deciding whether scheduling, machine differences or nondeterminism caused it.

Compiler errors, infrastructure failures and empty suites require investigation. They cannot pass by retry. The monitor leaves ignored Java comparisons, broad pack runs, downstream applications and desktop acceptance to their own checks. For a shared change, finish with [the comparison workflow](api-parity.md) and the relevant [player test](../NORTH_STAR.md).
