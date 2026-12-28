# The recorded sessions (`agent/session`)

Five short sessions on a real NeoForge 1.21.1 server with 66 ATM10 mods, each recorded once on plain Java and replayed with the drop-in. They answer two separate questions: is the outcome the same (a gate, worth no points), and how fast is the whole server process against plain Java (a real ratio, never a pass; from `journey` alone, where plain Java runs beside it).

| command | what |
| --- | --- |
| `bun agent/session.ts score [<session>...]` | builds the jar and replays every session, or those named: `journey` beside plain Java, the others two at a time. Prints speed, the outcome gate and the work seen in Blood. All five do not fit in the five minutes a command gets on a busy machine: it then says NOT FINISHED, keeps what it has, and the same command goes on from there. Exits 1 when a gate fails or a kind of work never ran; speed never changes either |
| `bun agent/session.ts score --large` | the same for the three sessions on 218 mods (below), one at a time and about one to a command. They are not in the plain `score` |
| `bun agent/session.ts score --json` | one line: `{product, gate: {pass, why}, matched, total, features: [{id, pass}], speed}`. `speed.server.wholeProcess` is `{plainMs, dropinMs, ratio}`; `speed.client` is `null` because no client is recorded yet. A result is kept by the hash of the drop-in's sources, the harness and the recording, so asking again is instant; `--fresh` measures again |
| `bun agent/session.ts control <session>`, `dropin <session>` | one side alone against the recording |
| `bun agent/session.ts record <session>` | plays `script.ts` on plain Java and writes `recording/<session>/`. Only for a changed script or harness, never for a changed drop-in |

One command runs in a checkout at a time: a second waits for the first, and uses its result if it asked for the same. Other checkouts run beside it. A side that crashes or derails is `finished: false` in the JSON, with no `matched` or `total`: that is a failure, but not a score.

`session.ts`, `script.ts`, `pack.json`, `channels.json`, `base/`, `java/` and `recording/` are under the [truth pack](../../truth-pack/README.md)'s lock: `door` refuses a change to them without the recorder's signature. This page is not.

It needs the ATM10 8.7 server's `mods` and `libraries` (`~/.mmt/packs/atm10-8.7/server`, or `MCHYPER_SESSION_MODS=<mods folder>`), checked against the hashes in `pack.json`, and about 12 GB of free memory. No mod or game file is in this repo.

## The sessions

| session | what happens | ticks | packets sent | has to run in Blood |
| --- | --- | ---: | ---: | --- |
| `journey` | one player joins (login, NeoForge's negotiation of 633 channels, registries), places and breaks blocks and lamps, summons 120 creatures and 1,024 armor stands, flies over new land and back, saves, teleports so that saved land is read from disk, enters the Nether | 538 | 115,227 | all 13 kinds |
| `night` | one player in the open at night, 289 chunks around them: monsters spawn by themselves and from spawners, crops grow, leaves decay, ice melts, copper rusts, fire spreads (random ticks at 50 times the usual rate) | 314 | 26,971 | spawning and random ticks, lighting, path search, surroundings |
| `crowd` | six players among 480 creatures in a village: hunting, fleeing, working, a save in the middle | 254 | 478,411 | who sees whom, packets in batches, movement, block collision, entity search, path search |
| `base` | powered machines, furnaces, turning shafts, pipes, item storage, hoppers and redstone, all working | 304 | 6,199 | entity search, packets in batches, compression |
| `rough` | 652 creatures in water, lava, cobweb and boats, on ice and slime, with the ground changing under them | 364 | 38,495 | movement, block collision, path search, surroundings |

A session names only the work it was made to load, so the total does not count the same thing five times. `recording/<session>/input.json.gz` holds the bytes the server received, by tick and player. `outcome.json.gz` holds hashes of what plain Java answered: every packet as each client inflates it, in order, and every saved record (chunks, entities, points of interest, player, level, data files). Plain Java repeats all five exactly.

**Not recorded:** a restart from the crowd's save, and a whole large pack: the sessions below have 218 of ATM10's mods.

## On 218 mods

| session | what happens | ticks | packets sent | has to run in Blood |
| --- | --- | ---: | ---: | --- |
| `machines` | a late-game base: 12 copies of 14 machine set-ups working in 72 loaded chunks, a player flying over it | 205 | 14,679 | entity search, compression |
| `farm` | ten spawner rooms, water, two players' swords, hoppers that take the loot | 332 | 109,435 | nothing by itself yet |
| `apart` | four players explore new land 3,000 blocks from each other, then two of them join a third | 144 | 11,361 | nothing by itself yet |

`machines` and `farm` stand on a flat world, for the time land takes to make; `apart` is about land. A session that names no work is scored on its outcome alone. On these three a chunk that is not finished as the server stops counts only as begun: how many steps it got depends on the order of the work, which the drop-in may change. Every finished chunk is compared in full. (`apart` has 171 finished of 3,787.)

A start takes about two minutes, and up to five on a busy machine. When two plain runs differ, `bun agent/session.ts part <session> one`, then `two`, names the first random draw or background task where they part.

## Why two runs can be compared at all

A modded server does not repeat itself. `base/` (compiled into `java.base` with `--patch-module`) and `java/SessionAgent` take away what differs from launch to launch, in the same way on both sides:

- **One thread.** Background work queues and runs on the server thread when that would otherwise wait. A tick ends on a counted clock: 0.05 ms per background task, 50 ms per tick.
- **Clocks, seeds, UUIDs, `Set.of` order and identity hashes** repeat. Mods walk maps ordered by identity hashes, and 66 mods registered things in another order at every launch until these were fixed.
- **The network in step.** Each tick starts when the driver has everything the last one sent and the server has decoded everything the players sent, one player's packets before the next's. A chunk packet is written before the game goes on: it holds live height maps, which the game may otherwise change under the network thread.
- **No internet**, and mods load one after the other.

So wall-clock behaviour is not what this measures: a real server spreads the same work over its threads.

## What counts

- **Same outcome: a gate, worth no points.** In `journey` plain Java must repeat its own recording beside the drop-in. In every session every packet and saved record with the drop-in must hash the same. A drop-in that does nothing passes this, so passing earns nothing; failing makes that session's score 0.
- **`<session>.blood-ran.*`: work the harness saw Blood do.** The harness wraps every native method of the drop-in before it loads and counts the calls during the session. The drop-in's own manifest is printed for reading and scores nothing (a mismatch it admits fails the gate).
- **Speed: reported, never counted.** The headline is CPU time of the whole server process during the session, plain Java over drop-in, both at the same time; then its threads (from Linux, HotSpot's compilers and collector included), start-up, launch to exit, and the game method each family sits in. A family row is the calling thread only, so work moved to another thread looks free there and shows only in the whole process. One run repeats to about 10%.

`MCHYPER_SESSION_OPTIONS=backend=off` is the do-nothing drop-in: same outcome, **0** in every session. A deliberately wrong biome search is `fault=climate,shadow=0/1000000000`.

## On GitHub's runners, 2026-12-27

A pull request that changes the drop-in plays `journey` beside plain Java by itself; so does `gh workflow run dropin.yml --ref BRANCH`, and `-f sessions='["journey", "night crowd", "base rough"]'` plays all five on three runners, as `--ref hyper-v1` does without being asked. One job builds the jar and fetches the pack for the rest. `level.dat` keeps when the world was last played, on the harness's counted clock, which went 190 to 546 ms further on the recording machine than on a runner; that one field is left out of the outcome, and all eight sessions were recorded again with it left out (every packet, input and other saved record came out as before). The workflow sets the recorder's time zone, which the game saves.

`journey`, plain Java over drop-in, both at the same time, each row the runs of one version on separate 4-core runners:

| version | start-up | session, whole process | launch to exit |
| --- | --- | --- | --- |
| before | 0.92x, 0.96x | 1.10x, 1.12x | 0.99x, 1.02x |
| the optimising compiler kept off the drop-in's own class reading | 1.00x, 1.00x, 1.00x | 1.11x, 1.18x, 1.15x | 1.05x, 1.07x, 1.06x |
| and off the loader's and Mixin's | 1.06x, 1.05x, 1.07x, 1.11x, 1.08x, 1.05x | 1.20x, 1.15x, 1.14x, 1.13x, 1.05x, 1.16x | 1.11x, 1.09x, 1.10x, 1.12x, 1.07x, 1.09x |
| and off NeoForge's jar loader (`cpw.mods`): no gain, not kept | 1.05x, 1.06x, 1.07x, 1.08x | 1.12x, 1.17x, 1.07x, 1.13x | 1.08x, 1.10x, 1.07x, 1.10x |

The first start that costs less than plain Java's. What it was: HotSpot's own log of one start and session had the class reader's `readCode` compiled 17 times, 18.3 s of processor time, where the drop-in's whole extra compiling was 11 s.

## Speed of all five sessions, 2026-12-28

`gh workflow run dropin.yml --ref hyper-v1 -f pairs='[1]'`: plain Java and the drop-in at the same moment on one runner, two pairs a session; CPU time, plain Java over drop-in. Each column is a run of its own on other runners, so small differences between columns mean nothing.

**These are the replay's figures, on one thread.** On a real server most of making new land runs on other threads, so a tick there gains less than this table says.

| session | server thread, a tick: before | features and still water, `c2b16288` | terrain and light, `0eef7074` | surface, land beside mods' structures, `8dc6121c` | whole process, last run | start-up, last run |
| --- | --- | --- | --- | --- | --- | --- |
| `night` | 1.36x | 1.64x | 1.77x | **2.08x** (247.5 -> 118.9 ms) | 1.22x | 1.07x |
| `crowd` | 1.38x | 1.62x | 1.72x | **1.93x** (205.7 -> 106.8 ms) | 1.26x | 1.08x |
| `rough` | 1.26x | 1.44x | 1.57x | **1.78x** (90.4 -> 50.8 ms) | 1.10x | 1.05x |
| `base` | 1.34x | 1.54x | 1.69x | **1.77x** (56.4 -> 31.8 ms) | 1.15x | 1.06x |
| `journey` | 1.27x | 1.40x | 1.56x | **1.74x** (89.4 -> 51.3 ms) | 1.14x | 1.07x |

Runs: [before](https://github.com/Noisemaker111/mc-hyper/actions/runs/52191693086), [second](https://github.com/Noisemaker111/mc-hyper/actions/runs/52217587128), [third](https://github.com/Noisemaker111/mc-hyper/actions/runs/52219344953), [last](https://github.com/Noisemaker111/mc-hyper/actions/runs/52224003559); the last code gives plain Java's outcome in [all five](https://github.com/Noisemaker111/mc-hyper/actions/runs/52224013120). The whole process gains far less than the tick: 1.12x to 1.18x before, 1.10x to 1.26x now.

## Result, 2026-12-26

**30 of 30, and the outcome is the same as plain Java's in all five.** Again on trunk at `1d520e0f`, on GitHub's runners ([run](https://github.com/Noisemaker111/mc-hyper/actions/runs/52209373591), 2026-12-28), with everything the drop-in replaces up to #241; first at `c05f39e5`; `journey` read 1.05x on the whole server process (one run, busy machine). `night` was 0 of 4 when it was first recorded: natural spawning and random ticks in Blood changed the world from tick 81 on, which `journey` could not see and the part's own 3,117 checks did not find. #100 fixed it.

## Result of `journey` alone, 2026-12-25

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

**This replay is for the outcome, not the headline speed:** it forces one thread and a counted clock. Speed on normal threads and the real clock, with 20 players and 1,300 creatures, both sides at the same moment, 3.5 minutes: `bun tools/bench.ts ab --no-wait --target pack:<66-mod server folder> --scenario crowd --profile --b-agent build/mc-hyper.jar`. Ten pairs, 2026-12-25, load 14 to 42 on 12 threads, plain Java -> drop-in:

| pair | ticks/s | whole process, CPU ms a tick | main thread, ms a tick | tracking between ticks, ms | start-up |
|---|---:|---:|---:|---:|---:|
| 1 | 5.38 -> 5.64 | 288 -> 256 (1.12x) | 145 -> 126 | 40.6 -> 19.2 (2.1x) | 90 -> 105 s |
| 2 | 5.00 -> 5.13 | 279 -> 273 (1.02x) | 144 -> 134 | 40.9 -> 20.3 (2.0x) | 59 -> 68 s |
| 3 | 4.11 -> 4.26 | 278 -> 285 (0.97x) | 143 -> 136 | 52.9 -> 24.7 (2.1x) | 79 -> 92 s |
| 4 | 4.71 -> 4.60 | 268 -> 283 (0.95x) | 138 -> 126 | 34.0 -> 19.4 (1.8x) | 51 -> 55 s |
| 5 | 4.29 -> 5.14 | 276 -> 230 (1.20x) | 148 -> 124 | 60.3 -> 20.6 (2.9x) | 85 -> 98 s |
| 6 | 3.78 -> 5.31 | 313 -> 258 (1.21x) | 160 -> 131 | 46.3 -> 20.0 (2.3x) | 109 -> 122 s |
| 7 | 7.43 -> 7.51 | 231 -> 201 (1.15x) | 109 -> 109 | 20.4 -> 11.9 (1.7x) | 47 -> 55 s |
| 8 | 5.91 -> 6.44 | 274 -> 227 (not the same scene) | 133 -> 129 | 32.96 -> 19.51 (1.69x) | 95 -> 101 s |
| 9 | 6.40 -> 7.81 | 319 -> 233 (1.37x) | 143 -> 118 | 30.3 -> 3.3 (9.3x) | 44 -> 47 s |
| 10 | 4.83 -> 4.88 | 270 -> 258 (1.05x) | 126 -> 120 | 28.5 -> 5.2 (5.5x) | 80 -> 82 s |

**The fair comparison: both sides now do the same work** (pairs 12 to 14, 18, 21 to 27). Pairs 1 to 10 ran for a fixed time, so the faster side sent more chunks. Now the area is loaded first, both servers wait for each other, the 20 bots take one step per server tick, and 300 ticks are measured after 60 to warm up. `bench.ts` prints "same work: yes" only if steps are equal, chunks are within 2% and packets within 5%; otherwise its totals are not a result.

| pair | load | chunks sent | packets sent | whole server CPU, ms | time for the 300 ticks | main thread, ms a tick | network threads, ms a tick | start-up |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 11, before `net-protocol.wake`; packets 3.4% apart | 30 | 5,083 / 5,129 | 3.71 / 3.83 M | 68,385 -> 59,432 (1.15x) | 62.3 -> 60.7 s (1.03x) | 124.8 -> 122.4 | | |
| **12, with the wake-up fix** | 20 | 5,060 / 5,083 | 3.75 / 3.73 M | 65,179 -> 40,901 (**1.59x**) | 38.7 -> 29.9 s (**1.30x**) | 115.8 -> 88.0 | 45.1 -> 12.0 | 87 -> 94 s |
| **13, the same** | 22 | 5,100 / 5,060 | 3.99 / 3.86 M | 78,842 -> 51,742 (**1.52x**) | 58.1 -> 49.2 s (**1.18x**) | 137.3 -> 112.1 | 56.9 -> 16.0 | 95 -> 96 s |
| **14, with movement in Blood** | 13 | 5,106 / 5,106 | 3.73 / 3.76 M | 74,077 -> 48,289 (**1.53x**) | 49.0 -> 38.3 s (**1.28x**) | 129.1 -> 98.1 | 53.5 -> 16.3 | 52 -> 56 s |
| **18, with the surroundings checks** | 31 / 25 | 5,054 / 5,106 | 3.74 / 3.81 M | 83,152 -> 49,461 (**1.68x**) | 76.4 -> 50.3 s (**1.52x**) | 145.8 -> 101.6 | | 75 -> 77 s |
| **21, with entity and path searches** | 29 / 23 | 5,077 / 5,106 | 3.75 / 3.68 M | 86,678 -> 44,707 (**1.94x**) | 102.9 -> 54.2 s (**1.90x**) | 154.8 -> 94.3 | | 50 -> 51 s |
| **22, the same version, profiled** | 14 / 15 | 5,129 / 5,106 | 3.75 / 3.57 M | 81,462 -> 46,816 (**1.74x**) | 45.1 -> 30.4 s (**1.48x**) | 138.7 -> 91.7 | | |
| **23, with one look at the blocks around a creature, profiled** | 10 / 12 | 5,198 / 5,106 | 3.83 / 3.83 M | 81,744 -> 50,513 (**1.62x**) | 59.2 -> 33.9 s (**1.75x**) | 147.9 -> 96.5 | | |
| **24, the same** | 23 / 24 | 5,054 / 5,106 | 3.73 / 3.67 M | 68,664 -> 39,070 (**1.76x**) | 48.1 -> 32.6 s (**1.47x**) | 121.7 -> 78.6 | | 81 -> 87 s |
| **25, with the chunk tick in Blood, profiled** | 27 / 28 | 5,198 / 5,106 | 3.62 / 3.52 M | 74,210 -> 37,859 (**1.96x**) | 65.0 -> 52.6 s (**1.24x**) | 129.5 -> 81.3 | | 52 -> 54 s |
| **26, the same** | 17 / 15 | 5,083 / 5,060 | 3.98 / 4.14 M | 70,830 -> 42,842 (**1.65x**) | 54.6 -> 26.2 s (**2.09x**) | 124.0 -> 78.7 | | 66 -> 70 s |
| **27, with creatures' brains in Blood, profiled** | 15 | 5,060 / 5,060 | 3.96 / 4.00 M | 76,439 -> 44,887 (**1.70x**) | 45.1 -> 28.4 s (**1.59x**) | | | |

**On a GitHub runner, 2026-12-28** (`8dc6121c`; `gh workflow run dropin.yml --ref BRANCH -f sessions='["real-crowd"]'`; ATM10 with 218 of its mods where the pairs above have 66, 4 cores for both servers and the bots, 4 GB of heap each, so not to be set beside them): 213,080 -> 148,796 ms of whole-server CPU (**1.43x**) and 135.4 -> 84.3 s for the 300 ticks (**1.61x**), chunks 5,083 / 5,129, packets 4.82 / 4.91 M. One pair ([run](https://github.com/Noisemaker111/mc-hyper/actions/runs/52224783109)); its second pair's packets were 5.1% apart, over the limit, so it is no result. The land is loaded before the clock starts, so none of the work on new land shows here.

**Pair 27 has creatures' brains in Blood** (`entity-tick.brain`). In its profile `Brain.tick` takes 2.3x less than plain Java's (4,529 -> 1,987 ms of samples) and 1.55x less than in pair 25, about 3% of the drop-in's whole process. 91,746 brain ticks, 1,449 compared whole, none wrong. The whole-server ratio is again within the spread between pairs.

**Pairs 25 and 26 have the whole chunk tick in Blood** (`chunk-tick.walk`: natural spawning, random block ticks, weather draws). On CPU they read the same as the pairs before, within the spread between pairs; no extra whole-server gain is shown. The time ratios (1.24x and 2.09x) are far apart because other work on the machine came and went during both, so neither is a result to quote alone. In pair 25's profile the chunk tick itself takes 1.28x less than plain Java's (8.4 -> 6.6 ms a tick; `tick-map.py` shows 5.9 -> 5.3 because it files part of plain Java's under tickets). That is about 1% of plain Java's whole process. It was 11.6% of the drop-in's main thread in the version before and is 8.5% now; what is left is mostly spawns that do happen, counting creatures for the spawn limits, and the blocks' own ticks. No comparison in either pair was wrong. The locked replay: outcome identical, 5 of 5, whole process 0.99x (one player, one thread), so nothing gained there.

**Pairs 23 and 24 have one Blood look for all of a creature's questions about the blocks around it** (fluid, fire, wall, blocks that act on it, Lionfish API's fluid floor). The whole server gains nothing measurable over pair 22 from it. In the profiles these questions fell from 10.5% to 8.8% of the main thread: most of what is left is waiting for memory, since each creature's data is cold when its turn comes. 96,006 of its answers were compared in pair 23, none wrong. The locked replay: outcome identical, 5 of 5, whole process 1.06x. Large memory pages (`-XX:+UseTransparentHugePages`) were tried against that waiting, drop-in on both sides: 0.93x on CPU, 1.04x on time in one pair, so not used.

**Pair 22 is pair 21's version measured again**: 1.74x less CPU and 1.48x less time (packets 4.8% apart, just inside the limit, so a little of it is less work). What is left of the main thread in it is flat: walking 16% and villagers' thinking 12%, but no one piece inside them is over about 4%, and the rest is the game's and mods' own code. Lighting is about 1% of the server here and saving almost nothing.

**Pair 21 adds the search for entities in a box and a walking creature's path search, both in Blood** (`entity-tick.nearby-search`, `entity-tick.path-search`). It is one pair, on a busy machine, and plain Java's side saw the higher load (29 against 23 on average): read both ratios as upper figures. In a profile before the change the two searches were about 11% of the main thread, so they cannot explain the whole step from 1.68x; the load does part of it. Pair 19, on a quieter machine (load 11 both sides), read 1.72x less CPU (65,145 -> 37,851 ms) and 1.59x less time (41.0 -> 25.8 s) but is not counted: packets 6.8% apart, over the 5% limit. Pair 20 ran into the 5-minute limit. The locked replay with this version: outcome identical, 5 of 5, whole process 1.11x; 226,249 entity searches and 526 path searches answered in it, 3,551 and 24 compared, none wrong.

**Pair 18 adds what a creature asks about its surroundings** (`entity-tick.fluid-check`, `.fire-check`, `.path-hazards` in Blood; `.shape-overlap`, `.poi-search` are Java). It is one pair on a busy machine, and plain Java's side saw the higher load (31 against 25 on average), so read its time ratio as an upper figure; CPU is the steadier one. How much of the step from 1.53x comes from these parts is not separated. Before it, pair 16 is not counted (packets 7.5% apart; it read 1.73x and 1.44x, on a version whose outcome was wrong), and two tries ran into the 5-minute limit before plain Java had finished. The locked replay with this version: outcome identical, 5 of 5, whole process 1.02x; 51,966 movement steps, 238,589 fluid checks and 40,869 path checks answered in it, none of the compared ones wrong. The replay had failed the first version: its answers were right, but it no longer marked the chunks it looked at as used, and the server works through chunks in the order of those marks. The bench counts the marks now.

**Pair 14 has movement in Blood** (`entity-tick.movement`): `Entity.move` fell from 20.3% of plain Java's main-thread samples to 15.0% of a smaller total, 1.76x less time over the same 300 ticks. The whole server's gain is within what pairs 12 and 13 already gave, so no extra whole-server gain from movement is shown. What is left of `Entity.move` is mostly not collision: a mod's fluid check, the fire and lava check, and asking the game again about shapes because a mod changes them. A 15th pair is not counted: its drop-in side sent 2.3% more chunks, over the 2% limit (it read 1.54x and 1.31x). Three pairs before 14 gave no result: the bot that keeps the servers' clock could be dropped while joining, and one side then waited for ever; fixed, and a run with a bot missing now stops at once.

Pair 13's drop-in side sent 3% fewer packets, so take about 0.03 off its 1.52x at most. Between 11 and 12 the change is one fault of ours: with packets batched, the network thread went to sleep between them and the main thread paid to wake it for nearly every one (2.5% of its time in plain Java, 9.6% with batches). Packets sent without a flush now wait in the same queue for the flush that follows. The time for the ticks depends on the machine's load; nothing here is a frame rate or a promise for another pack. The locked replay with this version: outcome identical, 5 of 5, whole process 1.02x (one player, one thread).

**Pairs 9 and 10 brought the sweep: who sees whom is one Blood call a sweep** (`entity-tick.who-sees-whom`). Tracking as a whole fell from 30.2% of the main thread's samples to 11.7% in pair 9; 496 of its 30,747 sweeps were compared, none wrong. The whole server gained 1.37x at load 9 to 12 and only 1.05x at load 20 to 23. The two sides did not do equal work: the drop-in side sent 203 against 89 chunks a second in pair 9 and 100 against 30 in pair 10, and its average tick, which leaves out work between ticks, was longer in both (106 -> 117 ms, 149 -> 176 ms). That is why the scene was changed. Most of what tracking has left is sending the updates.

**Pairs 5 to 7 are the first with batched packets: the whole server process uses 1.20x, 1.21x and 1.15x less CPU a tick.** Ticks a second rose 1.20x and 1.40x under load, and 1.01x in pair 7 on a quieter machine (load 14; both sides also logged compilations), where the main thread was no faster: do not promise a higher tick rate from this. In pairs 5 and 6: Network threads: 49.9 -> 25.3 and 66.1 -> 31.2 ms a tick (2.0x, 2.1x) while sending more packets a second (43,000 -> 67,000 and 55,000 -> 71,000), 319,105 batches, 5,017 read back with the JDK's zlib, none wrong. Before that no whole-server gain was proved: pairs 1 to 4 were 0.95x to 1.12x. Start-up is 8% to 17% slower in pairs 1 to 7.

Pair 8 has the class scan in Blood: compiling 1.08x plain Java's a tick (1.15x to 1.37x in pairs 5 to 7 and 1, 2) and start-up 6% slower. Its plain side ended with 802 entities against 1,608, so its totals are not a comparison of the same scene. Pair 2 also carried a change since removed (mod-loading code kept off the optimising compiler: no gain). From pair 3 on, tracking installs its position hooks only once they pay: compiling fell from about 1.4x plain Java's to 1.08x (28.9 and 31.1 ms a tick) in pair 3, but was 1.34x again in pair 4 (25.7 and 34.4). Pair 4 added block collision in Blood: 1.07 million queries, 3 left to Java, 16,794 compared and none wrong; the collision scan itself went from about 6.2 to 4.7 ms a tick (1.3x), 1% of the main thread. The rest of entity ticking, over half the main thread, is still Java.

The outcome of the current version is checked in full: one replay on 2026-12-25 sent all 115,227 recorded packets, matched the recording exactly, and saved 3,068 of 3,068 records the same; Blood answered 57,866 block-collision queries in it, 920 compared, none wrong. The versions with batched packets and with who sees whom in Blood repeat it exactly too (229 sweeps in it, 19 compared, none wrong). The harness counts a sent packet where it is encoded (`PacketEncoder.encode`), since the steps after it are what a batch replaces; the bytes compared are still those read from the socket, and plain Java still repeats the recording with that counter.

**Where a tick goes** (`python3 tools/tick-map.py results/<profiled crowd results>`): plain Java, mean of pairs 5 to 7, 210.6 ms a tick, all of it:

| family | ms a tick | of the tick | of the main thread's work |
|---|---:|---:|---:|
| waiting: no free core, locks, disk (shared machine) | 69.5 | 33.0% | |
| **entity tracking: who sees whom, updates sent** | 53.7 | 25.5% | **38.6%** |
| **block collision and movement** | 26.1 | 12.4% | **18.8%** |
| villager and animal brains | 11.5 | 5.4% | 8.2% |
| rest of entity ticking | 10.4 | 4.9% | 7.5% |
| mods' entity events | 7.3 | 3.5% | 5.3% |
| pathfinding | 5.3 | 2.5% | 3.8% |
| goals and targeting | 5.2 | 2.5% | 3.7% |
| searches for nearby entities | 4.7 | 2.2% | 3.4% |
| spawning and random block ticks | 4.3 | 2.0% | 3.1% |
| fluid and inside-block checks | 3.7 | 1.7% | 2.6% |
| everything else, chunks, player packets | 7.0 | 3.3% | 5.1% |
| garbage-collection pauses | 2.1 | 1.0% | |

Nearly all of tracking is `ChunkMap.move`: each movement packet of each player asks every tracked entity again whether that player sees it, and the answer is almost always what it was.

**Not measured:** any client, the full pack (468 mods do not finish starting within 5 minutes on the shared machine), Windows, Fabric, Forge, other versions.
