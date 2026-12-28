# Opening an old world

The server converts a world of an older release once, before it opens it, with Minecraft 1.21.1's own
DataFixerUpper run on the Blood JVM (`WorldUpgrade.java`, started by `../mc-proto/world_upgrade.blood`). The old
folder is kept beside the new one as `<world>.before-upgrade-<data version>`; a conversion that cannot finish
leaves the world as it was, read-only. It needs a Java 21 class library and Mojang's 1.21.1 server jar, which it
takes from the server's folder or fetches. A 1.8.9 world of 1,760 chunks takes about five minutes, once.

After a change to `WorldUpgrade.java`: `bun blood-server/upgrade/build.ts`.

## Proof

Stock releases make the worlds, stock 1.21.1 says what they should become:

```sh
bun blood-server/upgrade/worlds.ts 1.12.2 /var/tmp/uw/1.12.2   # every block entity, item and entity kind
bun blood-server/upgrade/compare.ts stock <world> <dir>        # stock 1.21.1 loads and saves a copy
bun blood-server/upgrade/compare.ts diff <world> <world>
```

Run `stock` on the old world and on the converted one, then `diff` the two.

Things that are the same, of all block entities, entities, players and saved files:

| Release | Same | Release | Same | Release | Same |
| --- | --- | --- | --- | --- | --- |
| 1.8.9 | 268 of 271 | 1.13.2 | 229 of 232 | 1.18.2 | 302 of 304 |
| 1.9.4 | 2291 of 2293 | 1.14.4 | 260 of 263 | 1.19.4 | 318 of 320 |
| 1.10.2 | 2301 of 2303 | 1.15.2 | 265 of 268 | 1.20.4 | 359 of 363 |
| 1.11.2 | 2170 of 2172 | 1.16.5 | 267 of 270 | 1.20.6 | 359 of 362 |
| 1.12.2 | 194 of 196 | 1.17.1 | 300 of 302 | | |

What differs is random in stock too (a player's enchantment seed, a skin's fetched signature or whole profile, the
profession given a villager that had none), a tick's timing, where the joining player stood, or a file stock read and
did not write again (`chunks.dat`, 1.20.1's `random_sequences.dat`).
These runs converted with HotSpot running the same class; its output on the Blood JVM was identical on a 1,155 chunk
world.

After the Blood server has opened a converted 1.8.9 world, had a player in it and saved, stock reads the same
things from it, chance aside (37 of 39); of a 1.20.6 world, all but what moved in the seconds it ran.

Known gaps:

- The Blood server lets items, arrows and experience orbs marked `NoGravity` fall.
- Villages, temples and other structures of worlds before 1.13 are not carried over.
- Advancements and statistics files are not converted.
- Stock cannot upgrade a chunk that holds a flower pot or note block *item* carrying a tile entity; neither can this,
  and the world then stays as it was.
