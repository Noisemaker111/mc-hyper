# The recorded session (`agent/session`)

One player session on a real NeoForge 1.21.1 server with 66 ATM10 mods, recorded once on plain Java and replayed on plain Java and with the drop-in. It is the drop-in's exit check: same outcome, and less time per replaced family, in the same session.

| command | what |
| --- | --- |
| `bun agent/session.ts score` | builds the jar, replays both sides at the same time (2.5 to 4 minutes), prints outcome, time per family and what the engine did. Exits 1 unless every feature passes |
| `bun agent/session.ts score --json` | one line: `{product, matched, total, features: [{id, pass}]}`. A result is kept by the hash of the drop-in's sources, the harness and the recording, so asking again is instant; `--fresh` measures again |
| `bun agent/session.ts control`, `dropin` | one side alone against the recording |
| `bun agent/session.ts record` | plays `script.ts` on plain Java and writes `recording/`. Only for a changed script or harness, never for a changed drop-in |

It needs the ATM10 8.7 server's `mods` and `libraries` (`~/.mmt/packs/atm10-8.7/server`, or `MCHYPER_SESSION_MODS=<mods folder>`), checked against the hashes in `pack.json`, and about 12 GB of free memory. No mod or game file is in this repo.

## What the player does

Joins (login, NeoForge's negotiation of 633 channels, registries), places and breaks blocks and lamps, summons 120 animals and monsters and a crowd of 1,024 armor stands, flies 144 blocks over new land and back, saves the world, teleports back and forth eight times so that saved land is read from disk, enters the Nether, and leaves; 538 ticks. `recording/input.json.gz` holds the bytes the server received, by tick. `recording/outcome.json.gz` holds hashes of what plain Java answered: each of 115,227 packets as the client inflates them, in order, and each of 3,068 saved records (chunks, entities, points of interest, player, level, data files).

## Why two runs can be compared at all

A modded server does not repeat itself. `base/` (compiled into `java.base` with `--patch-module`) and `java/SessionAgent` take away what differs from launch to launch, in the same way on both sides:

- **One thread.** Background work queues and runs on the server thread when that would otherwise wait. A tick ends on a counted clock: 0.05 ms per background task, 50 ms per tick.
- **Clocks, seeds, UUIDs, `Set.of` order and identity hashes** repeat. Mods walk maps ordered by identity hashes, and 66 mods registered things in another order at every launch until these were fixed.
- **The network in step.** Each tick starts when the driver has everything the last one sent and the server has decoded everything the player sent. A chunk packet is written before the game goes on: it holds live height maps, which the game may otherwise change under the network thread.
- **No internet**, and mods load one after the other.

So wall-clock behaviour is not what this measures: a real server spreads the same work over its threads.

## What counts

- `control.*`: plain Java repeats its own recording, replayed beside the drop-in each time. If it does not, the rest means nothing.
- `packets.*`, `saved.*`, `outcome.*`: hashes with the drop-in equal the recording's.
- `engine.*`: each engine ran, stayed on and found no difference from the game in its own sampled comparisons.
- `faster.*`: CPU time of the whole game method the family sits in, at least 1.1x less than plain Java's in the same run: one run repeats to about 10% (with tracking switched off its row still read 0.93x). The network threads, the server thread and the whole process (compiling, garbage collection and the drop-in's own threads included) count too.

A drop-in with a deliberately wrong biome search (`MCHYPER_SESSION_OPTIONS=fault=climate,shadow=0/1000000000`) scores 10 of 174.

## Result, 2026-12-25

171 of 174 features. The outcome was identical in all three runs below. CPU ms of the last one, and the speed-up in each, plain Java and drop-in side by side on 12 threads:

| | last run | speed-up, three runs |
| --- | --- | --- |
| terrain | 12,296 -> 6,784 | 1.72x, 1.81x, 1.81x |
| chunk save | 3,807 -> 2,070 | 1.94x, 1.83x, 1.84x |
| packet compression | 1,484 -> 813 | 1.76x, 1.72x, 1.83x |
| lighting | 1,178 -> 1,000 | 1.14x, 1.25x, 1.18x |
| chunk load | 377 -> 324 | 1.15x, 1.11x, 1.16x |
| biomes | 1,139 -> 1,031 | 1.05x, 1.08x, 1.11x |
| entity tracking | 1,038 -> 945 | 1.07x, 0.96x, 1.10x: **not measurable** |
| packet decompression (4 compressed packets) | 4.1 -> 4.0 | 1.02x, 0.84x, 1.02x: **not measurable** |
| server thread | 60,148 -> 52,367 | 1.12x, 1.14x, 1.15x |
| network threads | 5,827 -> 5,126 | 1.14x, 1.06x, 1.14x |
| whole process | 141,720 -> 144,600 | 1.05x, 0.96x, 0.98x: **no gain** |

Biomes, chunk load and the network threads sit close enough to 1.1x that they may fail in another run. Decompression has next to nothing to do on a server. Tracking gains with many players, and this session has one. Much of the whole process is Java compiling its own code and collecting garbage in a server's first two minutes. Tracking's position hooks are not the cause: with them off (`trackPass=1`, `track=off`) it read 1.00x and 1.01x.
