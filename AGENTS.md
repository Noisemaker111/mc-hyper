# MC Hyper

Drop-in pure-Blood Minecraft server (`hyper-v1` trunk: `blood-jvm/`, `blood-mixin/`, `blood-mod-aot/`, `blood-worldgen/`, `blood-server/`, `blood-anvil/`, `blood-refract/`). Point it at an existing server or modpack folder to run any mod, plugin, loader (NeoForge, Fabric, Forge, Quilt, Paper/Spigot), and version faster by executing real game and mod bytecode directly in Blood, keeping worlds compatible with stock Minecraft.

## Working in this repo

- `../modding-accelerator` (MMT) owns shared loader/version knowledge and the Java-vs-Blood oracle (`mmt.cmd dev oracle blood-compat --all-known`, `mmt.cmd dev oracle check --blood`); run it first to batch whole missing subsystems instead of one-by-one fixes.
- Look for failures across all mods, not one pack at a time: `bun tools/mod-calls.ts` ranks the JDK calls mods make that `blood-jvm` answers itself, and `bun tools/jdk-diff.ts <blood-jvm binary> <JDK 21 home>` lists where those answers differ from Java's ([docs/jdk-diff.md](docs/jdk-diff.md)). Fix the top clumps first. `bun tools/mixin-scan.ts <blood-mixin binary>` does the same for what the weaver cannot weave, and runs Java's verifier over every woven class ([docs/mixin-scan.md](docs/mixin-scan.md); `--fabric` for [Fabric](docs/mixin-scan-fabric.md)).
- Before working a `blood-jvm/` stop, read [docs/jvm-gaps.md](docs/jvm-gaps.md) (`bun tools/jvm-gaps.ts` refreshes it): it starts with the missing natives a real HotSpot boot calls, in call order with arguments (`bun tools/jvm-record.ts` re-records them), then every other missing native and every JDK stand-in to delete. Fix them by class, in batches.
- `blood-jvm/` is the one VM for server and client ([docs/shared-jvm.md](docs/shared-jvm.md)). Keep it, `blood-mixin/`, and `blood-mod-aot/` shareable with `../mc-client-hyper`, and update `scoreboard.md` after each measured step.
- Verify against real read-only Mojang/modpack JARs and real `.nbt`/`.mca` data (using real Mojang `.nbt` and Jigsaw templates in `blood-worldgen/`) with bit-exact HotSpot parity; keep Mojang and mod JARs out of Git.
- The Blood edit loop is one test run on the Linux build host: `blood-t3 <pkg> -- test`. Use `blood-t3 <pkg> -- verify` (check, lint, scrubbed release tests) only for memory, FFI, or unsafe changes and releases. Keep `package.lock` at the workspace root and leave live ARK servers untouched.
- Land on `hyper-v1` with `door` (public repo, no push CI), checkpointing every 20-30 minutes instead of long unlanded loops.
