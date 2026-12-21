# MC Hyper

Use the [README](README.md) for the player outcome and the [scoreboard](scoreboard.md) for the current plan, version/loader matrix, pass conditions and evidence.

**North Star:** run **any existing mod and any modpack on any Minecraft version (`1.7.10`–`26.x`) and loader (`Forge`, `NeoForge`, `Fabric`, `Quilt`, `Paper`)** drop-in with zero JVM, shared across **MC Hyper** (Rust server), **Horizon** (`mc-client-hyper` client fork), and **MMT** (`modding-accelerator` version/loader rules and Java oracle). **Operating model:** Jon sets product direction (non-technical partner). Agents own implementation, proof across all three repos, honest scoreboard updates, and keeping trunk aligned (check CI cost before pushing private repos).

- Map the requested outcome across startup, execution, play and recovery. Tackle independent gaps together and follow dependent fixes through every affected repository. Update the scoreboard after each measured step with the result, denominator, first remaining gap and receipt. Use Git for the history.
- Implement shared Java, loader and game behavior from original bytecode, loader metadata and stock observations. Resolve exact providers and descriptors. Keep missing providers explicit. Preserve writes, callbacks and exceptions, and decide interpreter fallback before a frame executes.
- Keep world simulation, saves, transport and shared execution here. Horizon owns client integration and rendering. MMT owns version and loader data and Java reference scenarios. Commit each repository separately.
- Run the relevant checks from the [compatibility workflow](docs/compatibility-workflow.md). Use real desktop sessions for gameplay claims and disposable copies for packs and worlds. Compare performance on equivalent workloads after matching behavior.
- Keep the golden guard in `tools/land.ts` and the reference fixtures under `fixtures/golden/`. Keep public Rust module lists and dispatch tables alphabetical. Leave live ARK servers untouched.

**Ship:** land with `door` ([door.json](door.json): golden guard, binding lint, affected tool tests and affected crates, on the runner); PRs only at a milestone or when Jon asks. After each landing the runner runs `bun run check` and this PC runs the pack gates and regenerates the records (`bun tools/land-slice.ts --after`). GitHub runs nothing. Pack runs and desktop sessions are manual or release gates; no smoke tests.
