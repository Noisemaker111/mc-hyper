# Door two's score

Door two is a real modpack with no Java: its mods converted to native code once at install and running on the Blood server (`blood-server/`). This folder counts how much of each pack then does what it did on real Java. **Today that is 10 of 140, and no mod works.**

```
bun door-two/score.ts            # every recorded pack: N of M recorded features match
bun door-two/score.ts neoforge   # one pack: every feature, and what differs
bun door-two/score.ts --json     # one line for tools: product, matched, total and every feature's pass
bun door-two/score.ts --fallback # the same sessions on Mojang's own server run by `blood-jvm`: not door two
```

It needs `bun`, `blood`, `unzip` and `xz` on x86-64 Linux; the packs' jars are fetched on the first run and never enter Git. An unchanged result is answered from `~/.cache/mc-hyper/door-two/scores` (`--fresh` plays it again).

## What is missing

Measured on the packs' own jars (client classes left out) and on the Blood server running them, 2026-12-25:

| | 4 NeoForge mods | ATM10, 468 mods |
| --- | ---: | ---: |
| Minecraft methods and fields the mods use | 963 | 27,694 |
| of those, on the Blood server's stand-in classes, by name | 12 | not counted |
| Minecraft classes their mixins name | 82 | 1,366 |
| Minecraft classes they extend or implement | 21 | 1,007 |

1. **There are no Minecraft classes for a mod to talk to.** The Blood server keeps its own blocks, entities and items; a mod calls, extends and rewrites Mojang's. Nine stand-in classes exist, and they do not reach the server's world.
2. **Mixins have nothing to change.** They rewrite the inside of Mojang's methods, and the Blood server does not have those methods. `woven=0` in both packs.
3. **The mods' libraries are not there.** Fabric mods stop at classes such as `org/slf4j/LoggerFactory` and those of the mods they depend on. NeoForge mods are never constructed: nothing calls an `@Mod` class or fires its events.
4. **Blocks, items and entities are fixed.** The Blood server's registries are vanilla 1.21.1's; a mod's own block has no state, no save form and no network id, and the join handshake offers no mod channels, so the recorded players stop there.

## What a feature is

A pack is a list of public downloads in `packs/`. Its recording is one scripted player's session on that pack under real Java, three takes from one world. What all three agree on is what is asked for; what none of them did counts as extra.

- `<pack>.<step>#<group>`: what the server answered in one step, by group (blocks, entities, answers, player, joining, mod packets).
- `<pack>.chunks`: every whole chunk the player was sent. One that never came is wrong.
- `<pack>.saved#<group>`: what is on disk after the stop, where the session built it.
- `installs`, `starts`, `no-java` (one process, no Java library mapped), `mixins-land`, `mods-start`, `stops-cleanly`, `image-under-200-MB`, `starts-as-fast-as-java` (processor seconds until the port opens). A server with no mods working passes some of these.

The player is our own packet player, not Mojang's client, and stock Minecraft does not reopen the saved world here. A full score would still not be parity. The files here are not under the truth pack's lock yet.

## For the recorder

`record.ts <pack>` is the only thing here that starts real Java. It keeps finished takes under `~/.cache/mc-hyper/door-two/takes`, so a run that was cut short goes on where it stopped; `--fresh` starts over. Never record again to fit a changed `blood-jvm`.
