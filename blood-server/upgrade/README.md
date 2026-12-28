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

Compared on 1.8.9 (268 of 271 things) and 1.12.2 (194 of 196): what differs is random in stock too (a player's
enchantment seed, a skin's fetched signature, the profession given a villager that had none) or a tick's timing.
Those runs converted with HotSpot running the same class; its output on the Blood JVM was identical on a 1,155 chunk
world.

Known gaps:

- Saving: the Blood server's own save of a converted world still changes some entities.
- Villages, temples and other structures of worlds before 1.13 are not carried over.
- Advancements and statistics files are not converted.
- Stock cannot upgrade a chunk that holds a flower pot or note block *item* carrying a tile entity; neither can this,
  and the world then stays as it was.
