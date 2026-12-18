# MC Hyper

Build one Minecraft experience in Rust across every Java Edition version. A player should be able to open an existing pack, join a friend, change the world and find that change after reconnecting.

## Start here

- Run `bun tools/product.ts` from the server root. Check branches, local edits and the actual MMT consumers. Each folder has its own Git history and local instructions.
- Read `NORTH_STAR.md` for the next player action. Pick the earliest failing boundary and capture a minimal reproduction against stock before changing it.
- Run `bun tools/product.ts check` for component regressions and `bun tools/product.ts proof` for client gaps. Report the furthest action observed, the first divergence and the evidence that would distinguish the remaining explanations.

## Keep the same destination

- Easy installation and rollback are part of gameplay acceptance. Follow the drop-in checks in `NORTH_STAR.md`. Defer tuning until compatibility and gameplay are substantially complete, except when performance blocks use or testing.
- At handoff, leave a runnable reproduction with pinned inputs, the last passing player action, first failure and next test. Use the regression test and commit message to preserve why an approach failed.
- Change course when a stock comparison or a real constraint disproves the current approach. State what changed, which evidence survives and how the new approach reaches the same player action. Bring product tradeoffs to Jon.

## Parallel work

- Before substantial implementation, identify the player action, first unknown and proof that would resolve it. Use parallel subagents for independent investigations, fixtures and tests while the lead tackles the blocking decision. Keep dependent work inline until its prerequisite is proven. Check active assignments first. Use `delegate_task` with automatic routing and no model picks.
- For API gaps, reuse the pinned run and generate briefs with `bun tools/api-path.ts RUN SIDE FROM TO --plan "player action"` (see `docs/api-parity.md`). Dispatch only relevant, unclaimed signatures. For other work use the same Goal, Inputs, Ownership, Proof and Stop fields. Assign one discriminating comparison per worker. Give editors disjoint paths in separate worktrees. Never give a worker an entire gameplay system.
- Accept a result only with a reproducible observation and a control or a precise blocker. Reuse that evidence, resolve conflicts centrally and assign the next unlocked comparison. One owner integrates shared bindings and runs the combined stock comparison. Reserve a single owner per desktop, build directory and writable save. Record which gaps closed, required rework or remain blocked. Only the integrated live run proves the player action.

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
