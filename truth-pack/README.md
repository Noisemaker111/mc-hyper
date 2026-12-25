# Truth pack

What the real game did, recorded once, and the script that counts how much of it MC Hyper does too. The score is the report: nobody describes progress in their own words.

```
bun truth-pack/server/score.ts                   # Hyper MC server: N of M recorded features match
bun truth-pack/server/score.ts redstone          # one round: every feature, and what differs
bun truth-pack/server/score.ts craft/place-chest # one feature
bun truth-pack/server/score.ts --json            # one line for tools: product, matched, total and every feature's pass
```

Seconds, with no game, no client and no Java. It needs `bun`, `blood`, `unzip` and `xz`; the first run on a machine fetches Mojang's 1.21.1 server jar (for its data files, checked by hash) and compiles the server from nothing, a minute or two. Every run builds the server from its sources into a folder of its own: only what changed is compiled, and no finished server or old result is ever taken from a cache.

**The pack is still too small to report a percentage from.** It is one version, no mods or plugins, scripted play on quiet worlds, and it has no part builders cannot see. See [what is missing](#what-is-missing).

## For builders

Pick failing features, change the server, run the round again. You cannot change what is here:

- `truth-pack/**`, `blood-server/mc-proto/replay.blood` (the driver that plays recordings into the server) and the `truthPack` block of `door.json` are locked. `door` refuses a commit that touches them unless `server/MANIFEST` lists every locked file's hash and carries the recorder's signature.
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
| The moment of anything | 0.1 s outside stock's own earliest and latest, and as far again as those two lie apart | A packet waits up to a tick to be looked at, on stock and here; five takes show about half of how far chance goes |
| In a step where the client waited for a mob's blow | Any time in the step | A new zombie finds its target on one roll in five, and otherwise tries again a second later |
| What stock's takes did not all do | Not asked for, and not held against you in that step or a tick around it | Chance. A feature two of stock's own takes fail when scored against the others is left out in the same way |
| Where a thing is, and its speed | 0.25 blocks, 0.1 blocks a tick | Asked for only where stock's takes agree to a tenth of that |
| A sound's or particle's place; volume, pitch, spread | 0.5 blocks; 0.02 | The same |
| The clock when it is set | 21 ticks | It is told once a second |
| How much mobs roam | Half of stock's least to twice its most, strides a quarter longer | Where a mob strolls is chance, how much is not |
| Light that changes in play | Each section stock always relit has to be, to a light stock showed there; the moment is free, and other sections are not held against you | Lava creeps at the edge of view from when the server starts |
| Lists stock keeps in no order (effect swirls, attributes) | Compared as sets | They are ordered by memory address |
| Animals' idle voices, rain fading in, breath, burning and cooking counters | Not asked for | They run by chance or by the tick |

Stock's own takes, each scored against the rest before the unreliable features were left out, matched 92% of features. Taking any kind of packet away from a stock take lowers its score: movement, rotation, velocity, time and light are all counted.

Where the recorded client waited for a blow, the replay waits for yours, as long as the client would have, and then goes on from the recorded moment. Where it acted on seeing its food bar fall or its potion burst, the act waits for yours, by half a second at most. A replayed client cannot otherwise react: if MC Hyper goes wrong early in a round, later steps of that round can fail for it. It draws nothing, so nothing here is about how the game looks.

## What is missing

- **Scope:** other versions, Fabric, NeoForge, Forge, plugins, real logins with Mojang accounts, more than two players, other seeds, and worlds with random ticks, mob spawning and weather on. Most rounds start from region files stock made.
- **A held-out part:** builders can read every recording here.
- **A signing key builders cannot reach:** see below.

## For the recorder

`server/record.ts` is the one thing that boots the real server. It keeps every packet of every take in `~/truth-recordings/hyper-server`, which is not a cache: nothing can make it again, and the pack holds each file's hash. `record.ts <round> 7` adds takes until there are seven; `record.ts derive` reads the facts from them again without the game. A pack file is only ever written by `derive`, never by hand. If a script changes, put its old takes away and record it afresh.

`record.ts sign` has the key on the recording machine sign the list of locked files; each signature is logged there. **This does not yet keep builders out.** The key is readable by root only, but builders' accounts on the recording machine, and the build box and PC that reach it over SSH, can all become root there. It holds only once the key is made anew on a machine where no builder's account can become root. The compiler and its store also belong to the account that builds, so the scorer cannot vouch for them against that account.
