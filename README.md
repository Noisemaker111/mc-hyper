# What is in `docs/`

Each package explains itself in its own README; the list is in [the main README](../README.md#where-things-are). These pages are about more than one package, or about its tools.

| Page | What it is for |
| --- | --- |
| [server-gaps.md](server-gaps.md) | Telling missing server answers from wrong ones |
| [edit-check.md](edit-check.md) | Checking while you edit |
| [rejected-fixes.md](rejected-fixes.md) | Shortcuts that were tried or ruled out, and why |
| [object-layout.md](object-layout.md) | How `blood-jvm` lays out Java objects |
| [HISTORY.md](HISTORY.md) | Earlier stages of the project, and the tool failures that the checks under `tools/` guard against |

**Paused work.** Mods, modpacks and the Java drop-in are on hold. These pages are kept for when that work resumes:

| Page | What it is for |
| --- | --- |
| [bridge.md](bridge.md) | The contract between the drop-in's Java and Blood halves. Its terrain tables are still in use |
| [dropin-map.md](dropin-map.md) | The names of the work families the drop-in is split into |
| [server-map.md](server-map.md) | Finding slow code shapes in mod jars |
| [real-lag.md](real-lag.md) | The player-built base that the modpack tools can build |
| [density.md](density.md) | The terrain-noise experiment |

**Generated lists.** A script writes each of these from a real JDK, game or set of mods. They show the code as it was on the day they were written, which can be well behind today, so run the script again before you rely on one. Do not edit them.

| List | Written by |
| --- | --- |
| [jvm-gaps.md](jvm-gaps.md), `jvm-gaps.json`, [jvm-gaps-windows.md](jvm-gaps-windows.md) | `bun tools/jvm-gaps.ts` |
| [jdk-diff.md](jdk-diff.md) | `bun tools/jdk-diff.ts` |
| [mod-calls.md](mod-calls.md), `mod-calls.json` | `bun tools/mod-calls.ts` |
| [mixin-scan.md](mixin-scan.md), [mixin-scan-fabric.md](mixin-scan-fabric.md) | `bun tools/mixin-scan.ts` |

## Rules for these pages

- No live score is copied into a page. Link the branch it is published on.
- No speed, frame rate or memory figure until the rewrite is finished.
- Say what a check does and how to run it, not that something "matches". A reader can run the check.
- The server and the client link some C, so do not call them free of it. [AGENTS.md](../AGENTS.md) says where it is.
