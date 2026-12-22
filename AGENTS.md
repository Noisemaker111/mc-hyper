# MC Hyper

The goal: take any mod or modpack, on any Minecraft version (`1.7.10` to `26.x`) and loader (Forge, NeoForge, Fabric, Quilt, Paper), drop it in and play, with no JVM. MC Hyper is the Rust server, Horizon (`mc-client-hyper`) the client, and MMT (`modding-accelerator`) holds the version and loader rules and the Java reference.

The [README](README.md) says what a player gets. The [scoreboard](scoreboard.md) has the plan, the version and loader matrix, pass conditions and evidence; update it after each measured step with the result, the denominator, the first remaining gap and the receipt.

## Working on it

Follow an outcome all the way through startup, execution, play and recovery, taking independent gaps together and chasing dependent fixes into every affected repo (commit each repo separately).

Java, loader and game behavior comes from original bytecode, loader metadata and watching stock. Resolve exact providers and descriptors and leave a missing one explicitly missing. Keep writes, callbacks and exceptions as Java does them, and decide on interpreter fallback before a frame starts.

This repo owns world simulation, saves, transport and shared execution. Horizon owns client integration and rendering. MMT owns version and loader data and the Java reference scenarios.

- The [compatibility workflow](docs/compatibility-workflow.md) lists the checks for each kind of change. Gameplay claims come from real desktop sessions on disposable copies of packs and worlds, and speed comparisons from equal workloads once behavior matches.
- The golden guard is `tools/land.ts` with fixtures in `fixtures/golden/`. Public Rust module lists and dispatch tables stay alphabetical.
- Live ARK servers share these machines; leave them alone.

## Landing

`door` runs the golden guard, binding lint, affected tool tests and affected crates, then fast-forwards the trunk (`hyper-v1`). After landing the runner does `bun run check`, and this PC runs the pack gates and regenerates the records (`bun tools/land-slice.ts --after`). Pack runs and desktop sessions are manual or release gates. GitHub runs nothing; check CI cost before pushing to a private repo.
