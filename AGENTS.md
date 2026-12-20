# MC Hyper server and Java runtime

Run existing Java Edition mods on a Rust server. The player test is a change made in Horizon that survives restart, reconnect and reopening the save in stock. Use [one registered block](NORTH_STAR.md#one-block-across-three-repositories) as an acceptance check. Plan implementation by [shared capabilities across packs](docs/compatibility-workflow.md).

## Build reusable compatibility

- Start with the exact game, mappings, side, loader build, transformed classes, libraries and archive hashes. Names and paths locate candidates. Never derive a registry ID, behavior, side, dependency, provider or success from a filename, package, field spelling or folder. Follow the actual metadata, class files and stock observations. Keep missing or conflicting evidence explicit.
- Prefer running the original bytecode. Lower recurring instruction patterns only with state, exception and callback comparisons. Generate repeated data from verified Java references in MMT. Use a narrow host binding for external state. Never add pack-specific dispatch or treat a missing provider as null, empty or successful.
- Start from saved reports. Use `bun tools/pack-stops.ts RUN_A RUN_B --json` for distinct affected archive hashes and `bun tools/pack-reuse.ts MODS_A MODS_B SHARED_NAMESPACE` for static demand after verifying both mappings. Rank the earliest shared cause and retain a different pack as a control. Recheck full populations, initializer errors and individual registration losses. Record unknowns separately from failures.

## Choose the owner

- Run `bun tools/product.ts` in the server root. Check the actual branches, edits and MMT consumers. Expect `hyper-v1` here, the Horizon fork on local `main` with `horizon-mmt`, and `modding-accelerator` on `main`. The old client benchmark branch measures Java rendering.
- Keep simulation, saves, server transport and Java execution here. Horizon owns client bindings, assets, rendering and desktop automation. After a shared execution change, review the client's dispatch pin, run `bun ../mc-client-hyper/tools/hyper/sync-dispatch.ts --check` here and replay both products.
- Put version and loader knowledge, Java reference scenarios and ordered comparisons in MMT. Verify the MMT revision and input fingerprint in each process. Commit separately in each repository and inspect remotes before publishing. Horizon's only remote may belong to upstream.

## Find the first divergence

- Batch source reads with `bun run inspect-code FILE:10-24 'OTHER::literal'`. Add `--run RUN '@game/class.name::method('` for pinned bytecode. Use one call for related windows. Keep tool failures visible and wait for job completion instead of repeatedly reading log tails.
- Start from saved evidence. Use `bun tools/constructor-loop.ts RUN` for startup errors and `bun run edit-check --logs LOG ...` for recorded test outcomes. A completed probe can contain failures. Use `--require-clean` for startup, `--require-no-loss` for comparisons, and `--require-real` with real-jar test logs. See [the feedback guide](docs/edit-check.md).
- Check the T3 edit monitor's `.runs/edit-check-watch/latest.json` before launching another build. Start `bun run edit-check --watch` once per checkout if absent, or pass changed file paths to `bun run edit-check` for one check. A green retry after a failure stays suspect. See [edit feedback](docs/edit-check.md) for scope and logs.
- Start with the player action. Use `bun tools/api-demand.ts JAR_OR_DIRECTORY` and group callers by shared behavior and distinct jars. Index unchanged inputs once. [Constructor selection](docs/constructor-plan.md) covers overlapping failures, hidden initializer errors and previously successful callers.
- Use `bun tools/mmt-oracle.ts check` for one Java reference through the server interpreter, native execution and Horizon. For a smaller replay see [API comparisons](docs/api-parity.md). Preserve prior writes, callbacks and exceptions. Decide on fallback before entering the frame. Fail explicitly on a missing provider.
- Test independent callers and a failing control. Keep unknown dispatch visible. Require a nonzero input, state change and output or save round trip in packet, opcode and runtime tests. Match bytecode, IR and JDK contracts structurally across mods. Keep the name guard in `tools/lib/map.test.ts`.
- Capture the last proven action, pinned inputs and first difference. Repeat only with a changed input, prediction or diagnostic. Keep counterexamples with tests or in [rejected fixes](docs/rejected-fixes.md).

## Verify a session

- Generate one reference with `bun tools/registry-calls.ts --fabric --horizon --server-session --discovery`. Reuse it with `bun tools/registry-calls.ts --replay RUN --inventory`. Test replacement, removal and a throwing initializer. Leave explicit jar arguments out of the restart check.
- Check registration, ping, completion and delivery in wire order. The split reader must publish replies for consumed packets before waiting for another packet. A manual drain can hide a deadlock.
- Use `bun tools/product.ts check` for component regressions and `bun tools/product.ts proof` for client gaps. Require real desktop play for gameplay claims. Reserve full packs for a specific unresolved interaction or acceptance. Compare performance only after matching behavior.

## Parallel work

- Define the player action and unresolved question first. Check active assignments. Keep dependent work with the lead. Use automatic routing for independent comparisons, with one pinned index and separate worktrees for editors.
- Group `bun tools/api-path.ts` results by behavior. Assign each worker one comparison, its inputs, owned paths, proof and stop condition. Require a reproducible observation and negative control or a precise blocker.
- One lead integrates bindings and runs the combined comparison. Reserve one owner per desktop, build directory and writable save.

## Protect references and worlds

- Keep original packs and saves read-only. Use isolated profiles, disposable worlds and separate caches. Use `linkTree` for stock baseline capture and keep writable data isolated.
- Preserve `fixtures/golden/` and `tools/parity-diff.ts`. Keep the golden guard in `tools/land.ts` on `ready` and `queue`. Keep Calcite source and data out of the repository.
- Keep public module lists in `lib.rs` and dispatch tables alphabetical with one entry per line.
- Leave live ARK servers on `dev-box` untouched, including ports `7777-7799`, `7877-7878`, `8080`, `8790`, `27015-27035`, `27115` and `27120`.
