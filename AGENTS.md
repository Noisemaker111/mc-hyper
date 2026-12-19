# MC Hyper

Build one Minecraft experience in Rust across every Java Edition version. A player should be able to open an existing pack, join a friend, change the world and find that change after reconnecting.

## Start here

- Run `bun tools/product.ts` from the server root. Check branches, local edits and the actual MMT consumers. Each folder has its own Git history and local instructions.
- Read `NORTH_STAR.md` for player acceptance. Run `bun tools/api-demand.ts JAR_OR_DIRECTORY` on compiled inputs and `bun tools/compiled-proof.ts` for the isolated comparison. Reuse a verified run with `bun tools/compiled-proof.ts RUN SIDE` as described in `docs/api-parity.md`.
- For registration and item sync, generate one reference with `bun tools/registry-calls.ts --fabric --horizon`. Reuse it with `bun tools/registry-calls.ts --replay RUN --horizon` for Rust edits. Add `--server-session` for the real server loader and the throwing initializer. Use `--inventory` to include the generated hotbar on Compute. A native miss may enter the original bytecode only before the frame executes. Preserve throws and prior writes. Never retry a frame after a side effect or substitute a default for a missing provider.
- Verify register, ping, completion and item delivery in wire order. The split reader must publish consumed-packet replies before waiting for another packet. A session replay that manually drains replies cannot verify this. Use `windows_play.py BASELINE --registered RUN` for the isolated desktop comparison after the packet checks pass.
- For folder discovery, run `bun tools/registry-calls.ts --replay RUN --discovery` on those same inputs. Test replacement, removal and a throwing initializer. Keep the desktop restart proof free of explicit jar arguments so an empty registry cannot hide behind a manual provider.
- Run `bun tools/product.ts check` for component regressions and `bun tools/product.ts proof` for client gaps. Report the furthest action observed, the first divergence and the evidence that would distinguish the remaining explanations.

## Compatibility first

- Group callers by shared compiler, runtime or API behavior. Rank gaps by distinct dependent jars and callers. Fix the shared mechanism and test independent callers. Never implement a mod by name, add a special case for a sample pack or march through mods one by one.
- Use original bytecode as the reference. Compare isolated calls on the same inputs in Java and Rust, including mutated state, exceptions and callbacks where relevant. Include a failing control. A matching class, registration, possible target, stub or skipped call proves no behavior.
- Index unchanged inputs once and batch comparisons. Keep unknown dispatch and untested behavior visible. Measure tooling cost with equivalent outputs. Defer gameplay performance work until compatibility works.
- A stock ATM10 launch is never a prerequisite. Avoid recurring full-pack runs. Use a disposable integrated run only for a specific unresolved interaction or final player acceptance, including normal installation and rollback.
- Leave pinned inputs, the first divergence, the last proven action and a test that distinguishes the remaining explanations. Preserve counterexamples with their tests.

## Parallel work

- Before substantial implementation, identify the player action, first unknown and proof that would resolve it. Use parallel subagents for independent investigations, fixtures and tests while the lead tackles the blocking decision. Keep dependent work inline until its prerequisite is proven. Check active assignments first. Use `delegate_task` with automatic routing and no model picks.
- Use one pinned index. Group `tools/api-path.ts` results by behavior. Assign one unclaimed comparison per worker with Goal, Inputs, Ownership, Proof and Stop. Give editors disjoint paths in separate worktrees. Never give a worker an entire gameplay system.
- Accept a result only with a reproducible observation and a control or a precise blocker. One owner integrates shared bindings and runs the combined bytecode comparison. Reserve a single owner per desktop, build directory and writable save. Only the integrated live run proves the player action.

## Ownership

- Server trunk is `hyper-v1`. The old client benchmark branch measures Java rendering. The playable client belongs in the Horizon fork on `main`. Preserve upstream licenses and keep fork changes narrow.
- MMT on `main` owns version and loader knowledge. Server Map matching stays structural. Verify both consumers use the same input fingerprint before attributing a mismatch to gameplay.
- Commit separately in each changed repo. Inspect remotes before publishing. The client may have only the original Horizon upstream configured.

## Evidence and safety

- A repeat run needs a changed input, prediction or diagnostic. When a hypothesis fails, record the counterexample with the test or in `docs/rejected-fixes.md` and change direction.
- Keep original packs and saves read-only. Use isolated profiles, disposable worlds and separate caches. Real desktop play is required for gameplay claims. Measure speed against stock only after matching behavior.
- Keep `lib.rs` `pub mod` lists and dispatch tables alphabetical, 1 entry per line so parallel worktrees merge cleanly.
- Structural matching only: finders, fix families, and IR passes inspect bytecode/IR/JDK contracts only (`tools/lib/map.test.ts` fails on any mod or game name).
- Anti-Goodharting: `fixtures/golden/` and `tools/parity-diff.ts` are protected reference inputs; `tools/land.ts` enforces the golden guard on `ready` and `queue`. Every packet/opcode/thunk test must assert non-zero input -> state mutation -> output/save round-trip (zero count-only stub gates).
- Hard-link server folders (`linkTree`) for stock baseline capture; never touch live ARK servers on `dev-box` (ports `7777-7799`, `7877-7878`, `8080`, `8790`, `27015-27035`, `27115`, `27120`).
- Zero Calcite (AGPL-3.0) source or data in this repo.
