# Truth pack

What the real game did, recorded once, and the script that counts how much of it MC Hyper does too. The score is the report: nobody describes progress in their own words.

```
bun truth-pack/server/score.ts                   # Hyper MC server: N of M recorded features match
bun truth-pack/server/score.ts redstone          # one round: every feature, and what differs
bun truth-pack/server/score.ts craft/place-chest # one feature
bun truth-pack/server/score.ts --json            # one line for tools: product, matched, total and every feature's pass
```

Seconds, with no game, no client and no Java. It needs `bun`, `blood`, `unzip` and `xz`; the first run on a machine fetches Mojang's 1.21.1 server jar (for its data files, checked by SHA-1) and compiles the server from nothing, about a minute. Later runs rebuild only what changed.

## For builders

Pick failing features, change the server, run the round again. You cannot change what is here:

- `truth-pack/**`, `blood-server/mc-proto/replay.blood` (the driver that plays recordings into the server) and the `truthPack` block of `door.json` are locked. `door` refuses a commit that touches them unless `server/MANIFEST` lists every locked file's hash and carries the recorder's signature.
- `door` scores every commit that touches the Blood packages beside trunk itself. If one feature trunk matches is lost, the commit is refused, even if the total went up.

A recording that looks wrong is for the recorder: say so, do not work around it.

## What a feature is

A round is a scripted session (`server/rounds.ts`) of a windowless client made of Mojang's own 1.21.1 classes on a stock server. Each thing the script checks ends a step. A step's feature is everything stock showed the player in it: `round/step` for blocks, and `#player` (slots, windows, health, chat), `#entities`, `#effects` (sounds, particles, level events) and `#commands` (what commands answer) for the rest. `round-reopened` is the same world after a server restart, `round-other` the second of two players, and `saved-…` what is on disk after the server stopped. The `join`, `light`, `terrain` and `flat` rounds compare registries, tags, and every chunk's blocks, biomes, heightmaps and light.

Each round was played three times or more. Only what all takes agree on is asked for, and only what no take did counts as extra, so chance is never scored. Lists stock keeps in no order (a mob's effect swirls, a saved player's attributes) are compared as sets.

When a mob strikes is chance too: a new zombie finds its target on one roll in five and otherwise tries again a second later. Where the recorded client waited for a blow, the replay waits for yours, as long as the client would have, runs on for as long as stock did after its own blow, and then goes on from the recorded moment. Where it acted on seeing its food bar fall or its potion burst, the act waits for yours to have done so, by half a second at most. A mob's footsteps come at every so many blocks walked, so they are judged over the whole round, not step by step. After the last act it keeps ticking for as long as the client stayed to watch, plus the half second every feature may be late.

A replayed client cannot react: if MC Hyper goes wrong early in a round, later steps of that round can fail for it. It draws nothing, so nothing here is about how the game looks.

## For the recorder

`server/record.ts` is the one thing that boots the real server. It keeps full traces under `~/.cache/mc-hyper/truth/traces`; `record.ts derive` reads the facts from them again without the game. `record.ts sign` signs, using a key only root can read on the recording machine; each signature is logged there.
