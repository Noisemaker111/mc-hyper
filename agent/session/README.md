# The recorded sessions (`agent/session`)

**Paused.** These replays test the Java drop-in, which is on hold. The code and the recordings are kept, and nothing here is a claim that they pass today.

Each session is a scripted player on a real NeoForge 1.21.1 server with mods from ATM10 8.7, recorded once on plain Java. `agent/session.ts` replays what the server received, with the drop-in, and compares everything the server sent and saved with the recording.

| Command | What it does |
| --- | --- |
| `bun agent/session.ts score [SESSION...]` | Builds the jar and replays the sessions named, or the first five. What does not fit in the five minutes one command takes is left: it says NOT FINISHED, and the same command goes on from there. Exits 1 when an outcome differs or a kind of work never ran |
| `... score --large` | The same for the three sessions on the larger set of mods |
| `... score --json`, `--fresh` | One line for tools; measure again instead of using a kept result. A result is kept by the hash of everything it depends on |
| `bun agent/session.ts control SESSION`, `dropin SESSION` | Plain Java alone, or the drop-in alone, against the recording |
| `bun agent/session.ts part SESSION one`, then `two` | Finds the first random draw or background task where two plain runs part |
| `bun agent/session.ts record SESSION` | Plays `script.ts` on plain Java and writes `recording/SESSION/`. Only for a changed script or harness, never for a changed drop-in |

One command runs in a checkout at a time; a second waits for the first. `MCHYPER_JAR` names a jar to test instead of building one. The workflow [`dropin.yml`](../../.github/workflows/dropin.yml) plays sessions when started by hand, for example `gh workflow run dropin.yml --ref BRANCH -f mode=sessions -f sessions='["journey", "night crowd", "base rough"]'`.

It needs the ATM10 8.7 server's `mods` and `libraries` in `~/.mmt/packs/atm10-8.7/server`, or `MCHYPER_SESSION_MODS=<mods folder>` with `libraries` beside it. Every mod is checked against the hash in `pack.json`. No mod or game file is in this repository.

`agent/session.ts` and everything in this folder but this page are under the [truth pack](../../truth-pack/README.md)'s lock. Product changes do not touch them.

## The sessions

| Session | Mods | What happens | Has to run in Blood |
| --- | --- | --- | --- |
| `journey` | 66 | One player joins, builds, summons creatures, flies over new land and back, saves, and enters the Nether. Plain Java runs beside it | Every kind of work |
| `night` | 66 | A night in the open: monsters spawn, crops grow, leaves decay, fire spreads | Spawning and random ticks, lighting, path search, surroundings |
| `crowd` | 66 | Six players among 480 creatures in a village, with a save in the middle | Who sees whom, packets in batches, movement, block collision, entity search, path search |
| `base` | 66 | Powered machines, furnaces, shafts, pipes, item storage, hoppers and redstone | Entity search, packets in batches, compression |
| `rough` | 66 | Creatures in water, lava, cobweb and boats, on ice and slime, with the ground changing under them | Movement, block collision, path search, surroundings |
| `machines` | 218 | A late-game base of many machines, a player flying over it | Entity search, compression |
| `farm` | 218 | Ten spawner rooms, water, two players' swords, hoppers that take the loot | Nothing named |
| `apart` | 218 | Four players explore new land far from each other | Nothing named |

A session names only the work it was made to load. One that names none is judged on its outcome alone. In the three on 218 mods, a chunk that is not finished when the server stops counts only as begun, because how far it got depends on the order of the work.

`recording/SESSION/input.json.gz` holds the bytes the server received, by tick and player. `outcome.json.gz` holds hashes of what plain Java answered: every packet as the client inflates it, in order, and every saved record. When `level.dat` was last played is left out, because the harness's clock does not stop at the same moment on every machine.

## Why two runs can be compared at all

A modded server does not repeat itself. `base/` (compiled into `java.base` with `--patch-module`) and `java/SessionAgent` take away what differs from launch to launch, in the same way on both sides:

- **One thread.** Background work queues and runs on the server thread when that would otherwise wait. A tick ends on a counted clock.
- **Clocks, seeds, UUIDs, the order of `Set.of` and identity hashes** repeat. Mods walk maps ordered by identity hashes and register things in that order.
- **The network in step.** Each tick starts when the driver has everything the last one sent and the server has decoded everything the players sent. A chunk packet is written before the game goes on, because it holds live height maps.
- **No internet**, and mods load one after the other.

So these sessions do not show how a server behaves with its work spread over its threads, and a part of the drop-in that only works on other threads is not tested here.

## What counts

- **Same outcome: a gate, worth no points.** Every packet and saved record with the drop-in must hash the same as the recording. In `journey`, plain Java must repeat its own recording too. A drop-in that does nothing passes this; failing it makes the session's score 0.
- **Work seen in Blood: the points.** The harness wraps every native method of the drop-in before it loads and counts the calls. What the drop-in says of itself scores nothing, but a wrong answer it admits fails the gate.
- Processor time is printed for `journey` and changes no result.

Two checks of the check: `MCHYPER_SESSION_OPTIONS=backend=off` is a drop-in that does nothing and must score 0, and `fault=climate,shadow=0/1000000000` is a deliberately wrong biome search that must fail the gate.

Not covered by any session: a client, a full large pack, Windows, Fabric, Forge and other versions of the game.
