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
- `faster.*`: CPU time of the whole game method the family sits in, less than plain Java's in the same run. The network threads, the server thread and the whole process (compiling, garbage collection and the drop-in's own threads included) count too.

A drop-in with a deliberately wrong biome search (`MCHYPER_SESSION_OPTIONS=fault=climate,shadow=0/1000000000`) scores 10 of 174.

## Result, 2026-12-25

Outcome identical in both runs below. CPU ms, plain Java and drop-in side by side on 12 threads:

| | load 12 | | load 6 | |
| --- | --- | --- | --- | --- |
| packet compression | 1,415 -> 805 | 1.76x | 1,431 -> 834 | 1.72x |
| packet decompression (4 compressed packets) | 4.5 -> 4.4 | 1.02x | 4.5 -> 5.3 | **0.84x** |
| entity tracking | 952 -> 890 | 1.07x | 955 -> 992 | **0.96x** |
| chunk load | 365 -> 318 | 1.15x | 357 -> 321 | 1.11x |
| chunk save | 3,881 -> 2,002 | 1.94x | 3,846 -> 2,098 | 1.83x |
| lighting | 1,139 -> 1,003 | 1.14x | 1,202 -> 961 | 1.25x |
| terrain | 12,043 -> 6,997 | 1.72x | 12,153 -> 6,719 | 1.81x |
| biomes | 1,132 -> 1,083 | 1.05x | 1,161 -> 1,077 | 1.08x |
| server thread | 60,563 -> 53,868 | 1.12x | 59,887 -> 52,427 | 1.14x |
| whole process | 153,130 -> 146,450 | 1.05x | 143,050 -> 149,050 | **0.96x** |

Packet decompression, entity tracking and the whole process are at break-even and change sides from run to run. Decompression has next to nothing to do on a server. Tracking gains with many players, and this session has one. The whole process is mostly Java compiling its own code in the first two minutes, and it compiles more with the drop-in.
