# Door two's score

Door two is a real modpack with no Java: its mods converted to native code once at install and running on the Blood server (`blood-server/`). This folder counts how much of each pack then does what it did on real Java. **Today that is 23 of 140, all on the Fabric pack: its mods start and its recorded player joins and plays the session through, but no mod does anything in the world yet.**

```
bun door-two/score.ts            # every recorded pack: N of M recorded features match
bun door-two/score.ts neoforge   # one pack: every feature, and what differs
bun door-two/score.ts --json     # one line for tools: product, matched, total, which engine ran each session, and every feature's pass
bun door-two/score.ts --fallback # the same sessions on Mojang's own server run by `blood-jvm`: not door two
```

It needs `bun`, `blood`, `unzip` and `xz` on x86-64 Linux; the packs' jars are fetched on the first run and never enter Git. An unchanged result is answered from `~/.cache/mc-hyper/door-two/scores` (`--fresh` plays it again).

## Whose engine ran it

The mods talk to Minecraft's own classes, extend them and rewrite them, so those classes have to be there: 27,694 methods and fields in ATM10's case. They are, as a **temporary compatibility layer**. The pack's own loader runs inside the Blood server's process, woven and compiled at install, up to the point where Minecraft would start its server; by then every mod has started and registered its content. Mojang's server loop never starts. The Blood server owns the network, the world, the players and the clock, and calls into the layer only where the mods' own code has to answer.

Every score prints how much ran where, so Mojang's code cannot pass as ours. On the Fabric pack, 2026-12-25:

- **Starting:** 81 processor seconds (Java: 81), nearly all in the layer.
- **Playing:** 21% of 4.0 processor seconds on the Blood engine; 3.2 s in the layer, all of it one player's join (185 calls).

The share is the process's own processor time against the time the server spent inside the layer. The layer's figure is wall time, so on a busy machine it makes our share look smaller, never larger. The layer is to shrink, family by family, as the Blood engine takes over.

## What works and what is missing

| Fabric pack (Fabric API, Waystones, Balm, Clumps, FerriteCore, Let Me Despawn, Almanac) | |
| --- | --- |
| Mods started | 50 of 50 with the ones inside them, all 21 pieces of start code |
| Classes their mixins changed | 414 |
| Registered | 44 blocks, 55 items, 3,608 block states of their own |
| Joining | the mods' own code answers: registry sync, channels, tags, every registry |

1. **The mods' blocks and items are not in the Blood world.** They are registered in the layer and the client is told of them, but the Blood server cannot give, place or save one. A modded world is therefore served read-only unless `--write-world` is given.
2. **Nothing that happens in the world reaches the mods.** No tick, use, break or spawn is passed on, so a woven method runs only when the layer is called.
3. **The recipe list, the command list and the packets mods send in play are still vanilla's.**
4. **Many of the session's commands are missing or worded wrongly on the Blood server** (`execute if`, `data get`, `@s`), which is vanilla work.
5. **NeoForge packs are refused**, so that pack scores 0 of 69. (The 5 it had before were an empty server starting and stopping.)
6. **The installed image is 210 MB**, over the 200 MB limit.

## What a feature is

A pack is a list of public downloads in `packs/`. Its recording is one scripted player's session on that pack under real Java, three takes from one world. What all three agree on is what is asked for; what none of them did counts as extra.

- `<pack>.<step>#<group>`: what the server answered in one step, by group (blocks, entities, answers, player, joining, mod packets).
- `<pack>.chunks`: every whole chunk the player was sent. One that never came is wrong.
- `<pack>.saved#<group>`: what is on disk after the stop, where the session built it.
- `installs`, `starts`, `no-java` (one process, no Java library mapped), `mixins-land`, `mods-start`, `stops-cleanly`, `image-under-200-MB`, `starts-as-fast-as-java` (processor seconds until the port opens). A server with no mods working passes some of these.

The player is our own packet player, not Mojang's client, and stock Minecraft does not reopen the saved world here. A full score would still not be parity. The files here are not under the truth pack's lock yet.

## For the recorder

`record.ts <pack>` is the only thing here that starts real Java. It keeps finished takes under `~/.cache/mc-hyper/door-two/takes`, so a run that was cut short goes on where it stopped; `--fresh` starts over. Never record again to fit a changed `blood-jvm`.
