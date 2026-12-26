# Door two's score

**The number to report is the locked one, `bun truth-pack/server/score.ts --door-two` ([truth pack](../truth-pack/README.md#door-two)).** What follows is the builder's own look at one small session.

Door two is a real modpack with no Java: its mods converted to native code once at install and running on the Blood server (`blood-server/`). This folder counts how much of each pack then does what it did on real Java. On the Fabric pack the mods start, and the recorded player joins, places, opens, uses and removes a Waystone. On the NeoForge pack the mods start and the recorded player joins through NeoForge's own configuration and plays the whole session; the mods do not yet see the Blood world, so what a mod does there does not show.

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

- **Starting:** 55 processor seconds (Java: 81), nearly all in the layer. It was 77 until Blood worked out what the game keeps about each block state's shape (`blood-jvm/pack_shapes.blood`), once a shape instead of twice a state.
- **Playing:** 0.4% of the processor time is the Blood server's own, 14.2% compiled Java, 85.4% the Blood JVM on its behalf (the locked scorer's sampler, small Fabric pack). On the larger pack here, 4.7 s in the layer (562 calls), for one player's join and four deeds with a mod's block. The join was 2.7 s of it until the layer stopped writing what the Blood server tells a client itself; it is now 0.6 s, two thirds of that the list of commands, which is made once and kept. Most of what is left runs for the first time and pays for loading its classes.

The layer is to shrink, family by family, as the Blood engine takes over.

## What works and what is missing

| Fabric pack (Fabric API, Waystones, Balm, Clumps, FerriteCore, Let Me Despawn, Almanac) | |
| --- | --- |
| Mods started | 50 of 50 with the ones inside them, all 21 pieces of start code |
| Classes their mixins changed | 414 |
| Registered | 44 blocks, 55 items, 3,608 block states of their own |
| Joining | the mods' own code answers: registry sync, channels, tags, every registry |

The Blood world holds the mods' blocks and items: they are placed, given, named, sent and saved by their own ids. A click with or on one, a break and a mod's own menu go to the mod, which reads the world through the Blood server's chunks; what it changes, sends or spawns comes back into the Blood world, with whatever data it put on an item.

1. **Time passes only for the mods' own blocks.** The ticks they ask for, their random ticks, their block entities and the server's tick event reach them, each in the Blood world's order and saved with the chunk (`blood-server/mc-proto/mod_ticks.blood`). A mod that changes what a mob, orb or item does by itself (Clumps, Let Me Despawn) still does nothing, because of the next point.
2. **Mobs, dropped items, orbs and other players of the Blood world are not in the layer**, so a mod does not find them.
3. **Fire and flowing water do not know a mod's block.** Its boxes, hardness, tools, blast resistance, friction, water, and what connects to it, stands on it or pushes it are read from the mod (`blood-server/mc-proto/mod_facts.blood`), but water does not flow out of it and fire takes it for a block that does not burn.
4. **A mod's block does not hear that a vanilla block beside it changed**, and what it adds to a player is not saved.
5. **Recipes of a kind only a mod's code can work do not craft.** All others do: the mods' recipes are read once at start, and the Blood server crafts, cooks, cuts and smiths by them and sends them. A command only a mod knows goes to the mod.
6. **A pack may have any number of block states.** The Blood world keeps each in 32 bits; what a world saves (a section's packed words) is as wide as before, and only the copies made to work on one (light, meshing, a chunk's blocks for the layer) are wider. Chunks are sent as a client's registry reads them: ceil(log2(states)) bits a block in a section that holds many kinds, 17 for the locked NeoForge pack's 93,473 states (`blood-server/mc-world/palette.blood`). The game's own tables (`*_1211.blood`, `worldgen`) still know only its 26,684 states; a pack's block reads in them as `FOREIGN_STATE`, and what has to tell a pack's blocks apart asks `ModBlocks` and `ModFacts`.
7. **The locked NeoForge round matches 105 of 159** (`bun truth-pack/server/score.ts --door-two neoforge`, 2026-12-26, one round and not the score; 76 and 50 earlier that day, 0 before that, out of time). The server starts the pack (20 mods, 2,450 blocks, 93,473 states, 3,387 items), plays the recorded session, stops, and starts again on the world it kept, in 4 min 40 s on a quiet build host. A start is about 100 s to the first tick and the replay 29 s (149 and 37 before, by hand). What brought it down: lambdas, hashes and equality of boxes and classes, `Optional` and `Unsafe` in compiled code; and the game's shapes joined in Blood (`blood-jvm/shape_join.blood`), which mods ask for some 745,000 times a start. Blocks placed by commands go through the mods' own code (cleared, shaped, set, told), mods' fluids flow on their own ticks, their windows, block events and advancements reach the player, and the thread that runs them is in NeoForge's server group, which is how a mod asks which side it is on. A record's `equals` and `hashCode`, a `Reference`'s referent and the game's own cache of the last chunks run as compiled bytecode, and compiled code no longer leaves at every method a mixin merged. All of the shapes were compared once with what the game's own code answers: none differ, and 1.4% are of a kind left to the game's code. The answers kept about a shape now hold for every shape like it, not only for the same object. In the shared VM, a store of the wrong kind of object into an array throws no `ArrayStoreException` from compiled code. Left out, and said at start: 18 recipes whose items carry data only their mods can read (Supplementaries' way signs) and 2,293 recipes of mods' own kinds do not craft.

   **Mods' creatures, seats and boats live in the layer** (`blood-server/mc-proto/mod_entities.blood`): they are summoned, move, are ridden, used and killed through the mods' own code, are seen by who stands near, are saved with their chunks and come back after a restart (checked by hand: a hat stand, a cannon boat and a merchant summoned, saved, found again, one killed and gone for good). Clients hear of a mod's block entity once a tick, right after its block, as stock tells them.

   **What is left of this round is mostly the recording's timing.** Stock refuses a move of more than ten blocks between two of its ticks, so in the recording some clicks were refused and others not, by where its ticks fell. The replay ticks every 50 ms from its own start, so it cannot refuse the same ones, and an answer to a teleport can come before the teleport. Most of the 54 features that differ look to follow from that (read by hand, not proven one by one). They need a recording that says when stock ticked, which only the recorder can make.
8. **NeoForge: the mods start, the player joins and the mods' deeds show in the Blood world** (Waystones placed, used and removed; 46 of 69, builder's own run). The VM's world and shape natives (`blood-jvm/pack_world.blood`, `pack_shapes.blood`) bind under both loaders' names through one table (`bun tools/game-names.ts` writes `blood-server/mc-proto/mod_names.blood` from the two real mapping files), and the start fails, naming it, if a native has no class or method to bind to. What was wrong for deeds was a class name the table did not hold: the layer's packet filter spelt its classes without a package (`class_2708`), so the layer's position packet and its confirm never came back and the game's own handler dropped every click while it waited for the confirm. NeoForge's server and level tick events are posted on the pack's own event bus. Still different from Java: `neoforge:auxiliary_light_data` after each chunk and `neoforge:custom_time_packet` (NeoForge's own packets, which the Blood server does not yet send), the Waystone's block-entity data and the orbs, as on Fabric. NeoForge's pack weaves with its own Sponge Mixin on every start (a minute for 7 mods). **ATM10's 468 mods do not start yet:** stopped by hand after 288 s, a first start had 138,000 classes loaded, had made its mods and was registering their blocks, with no failure it could not go on from (2026-12-26, one run). Joining block shapes was more than half of the time after the first two minutes, because FerriteCore's getters on the shape classes made Blood leave every join to the game's own code; `blood-jvm/mod_changes.blood` now tells a mod that changes a method from one that only adds to the class. Over 3.2 million joins of ATM10's own shapes came out the same both ways. Working out which mod reads which took two minutes of that in Java's own loop, the cube of the number of mods; `blood-jvm/module_graph.blood` does it with bits, and the same point is reached at 165 s instead of 217. The Mixin lines "maximum level supported by this version of mixin (JAVA_13)" and "Class version 65 required is higher" are in real Java's log of the same loader too. What NeoForge reads out of every mod's classes at each start (names, parents, annotations) the VM now cuts out of the jars itself (`blood-jvm/mod_scan.blood`) and hands to NeoForge's own visitor; signed jars go NeoForge's way. ATM10's 577 jars, 145,092 classes, scan in 12 to 14 s where they took 80 s (HotSpot: 11 to 12 s on one thread), with the same findings in the same order as HotSpot's (`sh blood-jvm/conformance/mod-scan.sh`).
9. **The installed image is 210 MB**, over the 200 MB limit.

## What a feature is

A pack is a list of public downloads in `packs/`. Its recording is one scripted player's session on that pack under real Java, three takes from one world. What all three agree on is what is asked for; what none of them did counts as extra.

- `<pack>.<step>#<group>`: what the server answered in one step, by group (blocks, entities, answers, player, joining, mod packets).
- `<pack>.chunks`: every whole chunk the player was sent. One that never came is wrong.
- `<pack>.saved#<group>`: what is on disk after the stop, where the session built it.
- `installs`, `starts`, `no-java` (one process, no Java library mapped), `mixins-land`, `mods-start`, `stops-cleanly`, `image-under-200-MB`, `starts-as-fast-as-java` (processor seconds until the port opens). A server with no mods working passes some of these.

The player is our own packet player, not Mojang's client, and stock Minecraft does not reopen the saved world here. A full score would still not be parity. The files here are not under the truth pack's lock yet.

## For the recorder

`record.ts <pack>` is the only thing here that starts real Java. It keeps finished takes under `~/.cache/mc-hyper/door-two/takes`, so a run that was cut short goes on where it stopped; `--fresh` starts over. Never record again to fit a changed `blood-jvm`.
