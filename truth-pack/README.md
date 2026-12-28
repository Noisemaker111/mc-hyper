# Truth pack

What the real game did, recorded once, and the script that counts how much of it MC Hyper does too. It is an alarm that a merge broke something. How much of the game the server has is the [whole list](server-numbers/README.md)'s to say, not this one's.

```
bun truth-pack/server/score.ts                   # Hyper MC server: N of M recorded features match
bun truth-pack/server/score.ts --family redstone # the builder's quick check: one round (or a few, a,b,c) and what differs
bun truth-pack/server/score.ts --family plugins  # the same for a whole family: vanilla, clients, versions, plugins
bun truth-pack/server/score.ts craft/place-chest # one feature
bun truth-pack/server/score.ts --json            # one line for tools: product, matched, total, each family's count, every feature's pass;
                                                           # with no score, {product, finished: false, error} and exit 1
bun truth-pack/server/score.ts --door-two        # Hyper MC door two: the same for servers with mods, and whose code ran
```

No game and no client runs, and no Java but the class files door two's mods need. It runs on Linux and Windows and gives the same score on both. It needs `bun`, `blood`, `git`, `curl` and a `tar` that knows xz (Windows has one); the first run on a machine fetches the servers, mods and plugins it plays on (each checked by hash), lets their own installers unpack them, fetches the Blood packages the server's lock names, and compiles the server from nothing, some minutes. Every run builds the server from its sources into a folder of its own: only what changed is compiled, and no finished server or old result is ever taken from a cache. Trunk has a build folder of its own, so it is compiled once when trunk changes, and never twice at a time. Each part of the work says its name and how long it took, and a run that fails or passes 285 seconds says which part it was in.

The merge queue runs the whole score for every change and publishes its own result on the [`score` branch](https://github.com/Noisemaker111/mc-hyper/blob/score/README.md); nobody types one. A round that ran out of time among the others is played once more by itself, and then counts as it is. A server gets 20 seconds to begin its recording and 110 to play a session. One with plugins gets three minutes to begin and one with mods four, for a first start, which is compiled and kept. The limits are the same for a quick check and for the whole score. How long each such server took to begin and to play is printed, and is `times` in the JSON; one that ran out of time says in which of the two.

**The pack is still too small to report a percentage from.** It is scripted play on quiet worlds, and it has no part builders cannot see. See [what is missing](#what-is-missing).

## What is in it

| Family | Recorded on | Features | Matched when added, 2026-12-25 |
|---|---|---|---|
| Vanilla 1.21.1 | 32 rounds with Mojang's own client code | 931 | 867 to 881, by the server's version that day |
| Clients of other releases, joining a 1.21.1 server | 1.8.9, 1.12.2, 1.16.5, 1.18.2, 1.20.1, 1.21.4, 1.21.11, 26.4.1 | 210 | 33 |
| Servers of other releases | the same eight, and 1.21.1 | 459 | 14, all on 1.21.1: the server refuses the other releases' folders |
| Plugins | Paper 1.21.1 with 15 plugins | 52 | 3 |
| Mods (door two, its own product and number) | Fabric 1.21.1 with 7 mods and with 9 and what they need, NeoForge 1.21.1 with 9 and what they need | 249 | no score yet, see below |

A client of another release is asked only for steps in which its script and 1.21.1's name the same things. Its pages of blocks, items and mobs mostly differ from 1.21.1's, so apart from 1.20.1 those are not checked for clients: that needs stock 1.21.1 recorded playing each release's pages.

A family's arrival changes the total, not the server: a total from before it cannot be compared with one from after. The server rolls dice of its own, and stock's takes show only some of what the game may roll. So a feature that misses is played again on five other throws of the dice and counts if it matches on at least half of the six; the score names the ones that did not match on the first. Every such throw is played, however slow the machine: a recording plays on its own clock and gives the same packets each time, so one commit has one score, and a run without the time to finish has none. What the server does wrong it does wrong on every throw. A change has lost a feature only when it fails six times. Door two is played once: its servers take minutes to start.

The rounds of the last four families (`server/wide.ts`) are played by our own packet player (`server/player.ts`), not by Mojang's client, because no one client speaks to all of them. They walk through every block, item and mob the server registers, a chest, a furnace, digging, fighting, hunger, death, commands and chat, or every mod's content, or every plugin's commands, and then the same world after a restart. What a client of another release is asked for is what that release and 1.21.1 both show their own clients.

## Door two

The rounds with mods are door two's score, and count nowhere else. The number of matches says nothing of whose code produced them, so the scorer also measures that, from outside: while a recording is played it stops the server 200 times a second and reads each running thread's stack (`server/engines.ts`). A sample is the Blood server's only if neither compiled Java nor the Blood JVM is anywhere on that stack. Compiled Java is Mojang's classes, the mods and Java's own library together. The time a pack takes to start is not in it.

**There is no door two score yet.** NeoForge packs are refused, the larger Fabric pack stops in a mod's start code, and the small one takes longer than the scorer's four minutes to install and start on the busy build machine. One earlier build of the server got through the small pack's first session: 44% of processor time in the Blood server, 9% in compiled Java and 47% in the Blood JVM on its behalf (572 samples). `door` does not run this score.

The compiled mods are kept between runs in `~/.cache/mc-hyper/truth/installed`, as a host keeps them, and compiled again when the weaver or compiler changes. That folder is the builders' own, so on this point the scorer takes their word.

## For builders

This is the alarm: work is picked from the whole list (`server-list` branch), not from here. When a merge lost a feature, change the server and run its round with `--family`. That check builds in your own checkout, so no other builder's build holds it up, and it plays the same server again without building it. With three builders at once, each with a fresh edit, on a machine at load 24, it took 11 to 12 s where the shared build took 16 to 32 s (2026-12-25); with nothing to build it takes 2 to 4 s. The first build in a new checkout takes about 50 s, once. It is not the score: a total for a part does not add up with others, because the same feature asked for in two rounds counts once in the full score.

You cannot change what is here:

- `truth-pack/**`, `blood-server/mc-proto/replay.blood` (the driver that plays recordings into the server), the drop-in's [recorded sessions](../agent/session/README.md) and the `truthPack` block of `door.json` are locked. `door` refuses a commit that touches them unless `server/MANIFEST` lists every locked file's hash and carries the recorder's signature.
- `door` scores every commit that touches the Blood packages beside trunk itself. If one feature trunk matches is lost, the commit is refused, even if the total went up.

A recording that looks wrong is for the recorder: say so, do not work around it.

## What a feature is

A round is a scripted session (`server/rounds.ts`) of a windowless client made of Mojang's own 1.21.1 classes on a stock server, played five times or more. Each thing the script checks ends a step. A step's feature is everything stock showed the player in it: `round/step` for blocks, and `#player` (slots, windows, health, chat, a trader's offers), `#entities`, `#effects` (sounds with volume, pitch and place, particles with place, count and spread, level events) and `#motion` (where things are and how they are thrown). A session has one feature each for `time`, `light-changes` and `roaming` (how much each kind of mob walks, turns its head and is heard, and its longest stride). `round-reopened` is the same world after a server restart, `round-other` the second of two players, and `saved-…` what is on disk after the server stopped: `saved-player` is one feature. The `join`, `light`, `terrain` and `flat` rounds compare registries, tags, and every chunk's blocks, biomes, heightmaps and light, exactly.

What is not a feature, because it would be padding: what `/setblock`, `/fill` or `/give` answer while a script sets its scene (only the `rules` and `socket` rounds ask for commands' answers), and the same thing asked again. Two steps that ask for the same are one feature, which has to match both times. What stock never did counts against the step it happened in; there is no feature for having done nothing wrong.

The `socket` round is played over TCP and RCON in real time: the server list's answer, framing, compression and all. A frame the game's client would leave over ends the round. All other rounds are played in memory. Every click says it saw an old state of its window, so the server has to answer with the whole window: what the client guessed is no answer.

## How exact

Everything stock did every time has to happen in the same order, as often, and at its moment. These are all the ways it may differ, each because stock differs from itself:

| What | How far | Why |
|---|---|---|
| When a tick falls | Not at all: every wide take is moved by less than 50 ms, so that stock's ticks fall where the replayed server's do | Stock ticks from whatever moment it was up; an act just before a tick would otherwise be replayed just after it |
| Commands given on each other's heels, with nothing told to the client between them | Played in one tick | Stock ran them all before it told of any, whichever side of a tick's edge each was written on |
| Mobs that burn by day (zombies, skeletons and their kin, drowned, phantoms) | May catch fire in the step they come in | `Mob.isSunBurnTick` throws a die each tick; stock's takes show it in every release |
| Which take is played | The one whose steps ran least past their usual length | A server that froze for half a second did in one tick what the replayed one does over ten |
| The moment of anything | 0.1 s outside stock's own earliest and latest, and as far again as those two lie apart | A packet waits up to a tick to be looked at, on stock and here; five takes show about half of how far chance goes |
| In a step where the client waited for a mob's blow | Any time in the step | A new zombie finds its target on one roll in five, and otherwise tries again a second later |
| What stock's takes did not all do | Not asked for, and not held against you in that step or a tick around it | Chance. A feature two of stock's own takes fail when scored against the others is left out in the same way |
| Where a thing is, and its speed | 0.25 blocks, 0.1 blocks a tick | Asked for only where stock's takes agree to a tenth of that |
| A sound's or particle's place; volume, pitch, spread | 0.5 blocks; 0.02 | The same |
| The clock when it is set | 21 ticks, heard within a second of `/time`; a clock packet outside the once-a-second beat is wrong | It is told once a second, and where in that second the command falls is chance |
| How much mobs roam | Half of stock's least to twice its most, strides a quarter longer, turns from a quarter of the least | Where a mob strolls is chance, how much is not |
| Light that changes in play | Each section stock always relit has to be, to a light stock showed there; the moment is free, and other sections are not held against you. A chunk is let off if you had sent all eight around it sooner than stock's slowest take had its light to tell | Lava creeps at the edge of view from when the server starts; stock tells of a chunk's light only while one beside it is unsent |
| Lists stock keeps in no order (effect swirls, attributes) | Compared as sets | They are ordered by memory address |
| Animals' idle voices, rain fading in, breath, burning and cooking counters | Not asked for | They run by chance or by the tick |

Stock's own takes, each scored against the rest before the unreliable features were left out, matched 92% of features. Against the finished pack every kept take has to pass in full: a demand one of them does not meet is dropped, and what one of them did beyond it is allowed. Taking any kind of packet away from a stock take lowers its score: movement, rotation, velocity, time and light are all counted.

Where the recorded client waited for a blow, the replay waits for yours, as long as the client would have, and then goes on from the recorded moment. Where it acted on seeing its food bar fall, its potion burst or something go, the act waits for yours, by half a second at most; where it only waited to arrive in a world or for the night to end, likewise (a second and a half for the night). An answer given at once is dated to the moment it was asked, not to the start of that tick. An old client's round is its own acts with 1.21.1's commands, so where the two recordings differ in how often a thing happens, anything between passes, the next step clears what the page before it left standing, whichever release's page that was, and the old client's take played is the one that kept closest to 1.21.1's pace. A replayed client cannot otherwise react: if MC Hyper goes wrong early in a round, later steps of that round can fail for it. It draws nothing, so nothing here is about how the game looks.

## What is missing

- **Forge:** its rounds are written and its world is made, but a take of a Forge server does not fit in the five-minute command limit. Quilt and Spigot have no rounds.
- **Real play:** logins with Mojang accounts, Mojang's client on anything but 1.21.1, more than two players, other seeds, and worlds with random ticks, mob spawning and weather on. Most rounds start from region files stock made.
- **A held-out part:** builders can read every recording here.
- **Proof that builders cannot reach the signing key.**

## For the recorder

`server/record.ts` is the one thing that boots the real server. It keeps every packet of every take in `~/truth-recordings/hyper-server`, which is not a cache: nothing can make it again, and the pack holds each file's hash. `record.ts <round> 7` adds takes until there are seven; `record.ts derive` reads the facts from them again without the game. A pack file is only ever written by `derive`, never by hand. If a script changes, put its old takes away and record it afresh.

`server/record-any.ts` does the same for the other families: `record-any.ts <round> 5` boots that round's real server five times, `derive` reads the kept traces again, and `pin` chooses the exact files of every server (`server/stacks.json`). Its traces are in `~/truth-recordings/hyper-server-wide`.

The wide rounds' takes are made on GitHub's runners, thirteen of each release and nine of each modded server: a slow machine takes over a second to place a page of blocks, and water creeps and mobs burn while it does. Every take the pack names is kept on the [`recordings` branch](https://github.com/Noisemaker111/mc-hyper/tree/recordings); put them in `~/truth-recordings` to derive. The vanilla, client and Paper takes were kept only on the machine that recorded them. A change to a locked file is a pull request of its own, titled "Scorer change", with no product code in it: the merge queue lands it when nothing trunk matches is lost and no recorded feature is gone. The compiler and its store belong to the account that builds, so the scorer cannot vouch for them against that account.
