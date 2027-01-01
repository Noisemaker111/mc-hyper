# Opening an old world (`blood-server/upgrade/`)

Minecraft 1.21.1 can convert the worlds of older releases. This server uses that same code, Mojang's DataFixerUpper, instead of a rewrite of it. `WorldUpgrade.java` hands each file of the world to the game's own fixer for its kind, and runs on [`blood-jvm`](../../blood-jvm/README.md) inside the server. `../mc-proto/world_upgrade.blood` decides when and starts it.

## What happens

Before the server opens a world it checks `level.dat`. If an older release than 1.21.1 wrote it and the world holds a block entity, an entity or a player, it is converted once:

1. The server finds Mojang's 1.21.1 `server.jar`: the one in the server folder, one it fetched before, or a fresh download made with `curl`. It is checked by hash. With no connection, put the file at `mchyper-upgrade/bundle.jar` in the server folder.
2. The world is copied to `<world>.upgrading` and the copy is converted.
3. Only if every file converted do the two change names. The old world stays beside the new one as `<world>.before-upgrade-<data version>`, or `-1.8` when it names no version.

If a single thing fails, nothing is swapped. The log lists each failure as `UPGRADE_FAILED`, and the world is served read-only as it was. The conversion also stops if the `.before-upgrade` folder already exists, because that is somebody's only copy of the old world.

It needs room for a second copy of the world and a JDK 21, found as for [plugins](../README.md#plugins). A large world takes a while; progress shows as `UPGRADE_AT` lines.

The converted `level.dat` carries a note of our own, `mchyper_begun_in`, with the old data version. The server uses it to go on taking commands as that release spelled them and answering in its words (`../mc-proto/old_release.blood`). Minecraft drops the note if it saves the world.

An old world that holds only blocks is not converted. Its chunks are read as they are by `../mc-world/old_chunks.blood`.

## What is converted

Chunks, entities and points of interest in the three standard dimensions, `level.dat`, `playerdata/`, and these files under `data/`: maps, `idcounts.dat`, raids, the scoreboard, command storage, `chunks.dat` and random sequences.

Not converted:

- Advancement and statistics files are copied as they are.
- Structure data that worlds before 1.13 keep in files such as `data/Village.dat` is copied but not moved into the chunks, where 1.21.1 looks for it.
- Dimensions other than the Overworld, the Nether and the End.

## Working on it

The server holds the compiled class as data. After changing `WorldUpgrade.java`:

```sh
bun blood-server/upgrade/build.ts      # needs a JDK 21 or newer and unzip; rewrites mc-proto/world_upgrade_jar.blood
```

The server JAR is obfuscated, so the Java names the game's classes by their short names from Mojang's 1.21.1 mappings.

## Checking it

`prove.ts` runs the whole comparison for one release. It has that release make a world with every kind of block entity, item and entity it knows, converts it, lets Mojang's 1.21.1 server load and save both the old world and the converted one, and lists every difference.

```sh
bun blood-server/upgrade/prove.ts 1.12.2                           # the same class, run on a JDK
bun blood-server/upgrade/prove.ts 1.12.2 --server <mchyper-blood>  # converted and saved by the Blood server
```

Run `build.ts` first. Releases 1.9 to 1.11 borrow the names 1.12.2 reported, so do 1.12.2 before them. Worlds and results are kept under `~/.cache/mc-hyper/upgrade-proof`; the report is `<release>.txt`, or `<release>.server.txt`.

The steps can also be run alone. The first two delete `<dir>` before they write to it.

```sh
bun blood-server/upgrade/worlds.ts <release> <dir>             # make the world
bun blood-server/upgrade/compare.ts stock <old world> <dir>    # Mojang's 1.21.1 loads and saves a copy
bun blood-server/upgrade/compare.ts diff <world> <world>       # list the differences
```

Two runs of Mojang's own server do not agree on everything either: random choices, the timing of a tick and where the joining player stood can all show up as differences.
