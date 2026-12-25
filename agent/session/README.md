# The recorded session (`agent/session`)

One player session on a real NeoForge 1.21.1 server with 66 ATM10 mods, recorded once on plain Java and replayed on plain Java and with the drop-in. It answers two separate questions: is the outcome the same (a gate, worth no points), and how fast is the whole server process against plain Java (a real ratio, never a pass).

| command | what |
| --- | --- |
| `bun agent/session.ts score` | builds the jar, replays both sides at the same time (2.5 to 4 minutes), prints speed (whole process, what it is made of, each family), the outcome gate and the work seen in Blood. Exits 1 when the gate fails or a kind of work never ran; speed never changes either |
| `bun agent/session.ts score --json` | one line: `{product, gate: {pass, why}, matched, total, features: [{id, pass}], speed}`. `speed.server.wholeProcess` is `{plainMs, dropinMs, ratio}`; `speed.client` is `null` because no client is recorded yet. A result is kept by the hash of the drop-in's sources, the harness and the recording, so asking again is instant; `--fresh` measures again |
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

- **Same outcome: a gate, worth no points.** Plain Java must repeat its own recording beside the drop-in, and every packet and saved record with the drop-in must hash the same. A drop-in that does nothing passes this, so passing earns nothing; failing makes the score 0.
- **`blood-ran.*`: work the harness saw Blood do.** The harness wraps every native method of the drop-in before it loads and counts the calls during the session. The drop-in's own manifest is printed for reading and scores nothing (a mismatch it admits fails the gate).
- **Speed: reported, never counted.** The headline is CPU time of the whole server process during the session, plain Java over drop-in, both at the same time; then its threads (from Linux, HotSpot's compilers and collector included), start-up, launch to exit, and the game method each family sits in. A family row is the calling thread only, so work moved to another thread looks free there and shows only in the whole process. One run repeats to about 10%.

`MCHYPER_SESSION_OPTIONS=backend=off` is the do-nothing drop-in: same outcome, **0 of 5**. A deliberately wrong biome search is `fault=climate,shadow=0/1000000000`.

## Result, 2026-12-25

Outcome the same, 5 of 5 kinds of work seen in Blood, and **no whole-process gain**. Two runs on a shared 12-thread machine at load 15 to 19; CPU ms:

| | plain Java | drop-in | ratio | do-nothing drop-in, own run |
| --- | --- | --- | --- | --- |
| **whole server process, session** | 170,440 | 170,430 | **1.00x** | 1.03x |
| **launch to exit** | 395,009 | 431,324 | **0.92x, slower** | 0.95x |
| server thread | 73,015 | 62,160 | 1.17x | 0.99x |
| garbage collection | 6,270 | 8,744 | 0.72x | 1.23x |
| terrain | 13,975 | 7,795 | 1.79x | 0.93x |
| chunk save | 4,175 | 2,638 | 1.58x | 0.94x |
| packet compression | 1,698 | 1,114 | 1.52x | 0.98x |
| lighting | 1,321 | 1,094 | 1.21x | 0.98x |
| biomes | 1,415 | 1,244 | 1.14x | 0.80x |
| entity tracking | 1,215 | 1,099 | 1.11x | 0.91x |
| chunk load | 431 | 431 | 1.00x | 0.97x |

Where plain Java's time goes: HotSpot's C2 compiler is 47% of the session (76.9 of 164.3 s) and 52% of start-up (112.9 of 218.4 s), more than the server thread (40% of the session). Work moved to Blood saves about 11 s on the server thread; compiling, collecting and the drop-in's own cost take it back.

**This replay is for the outcome, not the headline speed:** it forces one thread and a counted clock. Speed on normal threads and the real clock, with 20 players and 1,300 creatures, both sides at the same moment, 3.5 minutes: `bun tools/bench.ts ab --no-wait --target pack:<66-mod server folder> --scenario crowd --profile --b-agent build/mc-hyper.jar`. Three pairs, 2026-12-25, load 26 to 35 on 12 threads, plain Java -> drop-in:

| pair | ticks/s | whole process, CPU ms a tick | main thread, ms a tick | tracking between ticks, ms | start-up |
|---|---:|---:|---:|---:|---:|
| 1 | 5.38 -> 5.64 | 288 -> 256 (1.12x) | 145 -> 126 | 40.6 -> 19.2 (2.1x) | 90 -> 105 s |
| 2 | 5.00 -> 5.13 | 279 -> 273 (1.02x) | 144 -> 134 | 40.9 -> 20.3 (2.0x) | 59 -> 68 s |
| 3 | 4.11 -> 4.26 | 278 -> 285 (0.97x) | 143 -> 136 | 52.9 -> 24.7 (2.1x) | 79 -> 92 s |

**No whole-server gain is proved**: 0.97x to 1.12x is the noise of this machine. Tracking at half its cost repeats in all three; start-up is about 15% slower in all three. Pair 2 also carried a change since removed (mod-loading code kept off the optimising compiler: no gain). Pair 3 is the current version, where tracking installs its position hooks only once they pay: compiling fell from about 1.4x plain Java's to 1.08x (28.9 and 31.1 ms a tick). Entity ticking, over half the main thread, is untouched.

The outcome of the current version is checked in full: one replay on 2026-12-25 sent all 115,227 recorded packets, matched every tick compared (532 of 532), and saved 3,068 of 3,068 records the same.

**Not measured:** any client, the full pack (468 mods do not finish starting within 5 minutes on the shared machine), Windows, Fabric, Forge, other versions.
