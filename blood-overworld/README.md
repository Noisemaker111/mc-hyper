# blood-overworld

This package makes worlds the way Minecraft 1.21.1 does, for the Overworld, the Nether and the End. The tables it runs on are read out of the game's own classes by the Java programs in `oracle/`, not typed in by hand. The server uses it for every new chunk, and for `/locate`, `/place`, saplings and bone meal.

Its ground runs on kernels from [`blood-dropin`](../blood-dropin/README.md). The Java drop-in itself is paused, but these kernels are in use here, so a change to them changes the server's worlds. Random numbers, noise, block states and the jar reader come from [`blood-worldgen`](../blood-worldgen/README.md).

## Files

- `land.blood` is the way in. `Land.of_world` or `Land.of_kind` makes one world, `Land.learn` gives it the server jar's templates, and `Land.finish` makes a chunk. A chunk is done only when its eight neighbours have had their features too, because features reach across borders.
- `noises.blood`, `climate.blood`, `zoom.blood` and `spawn.blood`: the noises a seed gives, the biome of every 4×4×4 cell, the biome and warmth of one block, and where a new world's players start. `old_noise.blood` is the older seeding that the Nether and the End still use.
- `ground.blood`, `surface.blood` and `carver.blood`: stone, ore veins, water and lava; the top layers, badlands pillars and icebergs; caves and ravines. `nether_ground.blood` and `end_ground.blood` do this for the other two worlds. `land_kinds.blood` picks large biomes or amplified ground.
- `features.blood` reads which features a biome has and where they go. `feature_kinds.blood`, `trees.blood`, `ice_sea_caves.blood`, `sculk.blood` and `nether_end_features.blood` place them. `saplings.blood` grows a tree in a world that already exists.
- `structure_sets.blood` says where structures begin, and `structures.blood` which pieces a chunk gets. The pieces are in `mineshaft.blood`, `temples.blood`, `ruins.blood`, `jigsaws.blood`, `fortress.blood` and `end_city.blood`. `templates.blood` puts down the game's own templates, and `shapes.blood` gives fences, walls and stairs their form beside others.

Places that still have to settle when a chunk is first used, such as flowing water, are listed in `unsettled`. Whoever takes the chunk has to run them.

## The player's server jar

Structure templates are Mojang's and are never in this repository. They are read from a 1.21.1 server jar with `Land.learn`. Without one there are no fossils, igloos, shipwrecks, ocean ruins, ruined portals, villages, outposts, ancient cities, trail ruins, trial chambers, bastions or End cities.

## Known gaps

- Strongholds, ocean monuments and woodland mansions are not here. The server adds `blood-worldgen`'s hand-written ones, which are not the game's.
- A bee nest hangs on the first free side of its trunk. The game shuffles the sides with a random number no seed decides, so this cannot be matched.
- Where two neighbouring chunks both place a block, the later one wins. The game does not fix that order between chunks at the same distance; here it is x, then z.

## Making the tables again

Every `*_1211.blood` file is generated. Do not edit one: change its generator in `oracle/` and run that. They need Java 21 or newer, the 1.21.1 server with its real names, its libraries, and four classes from `agent/`:

```sh
javac -cp <game jars> -d <out> agent/src/main/java/mchyper/bridge/{TerrainGraph,TerrainNative,Native,NativeLib}.java blood-overworld/oracle/{ClimateTables,GroundTables,WorldKinds,FeatureTables,StructureTables,JigsawTables,PieceSteps,ShapeTables}.java
java -cp <out>:<game jars> mchyper.bridge.ClimateTables blood-overworld/climate_1211.blood
```

| Run | Writes |
| --- | --- |
| `ClimateTables` | `climate_1211.blood` |
| `GroundTables` | `ground_1211.blood` |
| `WorldKinds` | `world_kinds_1211.blood` |
| `FeatureTables` | `features_1211.blood`. It prints any kind of feature it has no code for, which becomes a 0 in the table |
| `StructureTables` | `structures_1211.blood`, and `jigsaws_1211.blood` beside it |

The layout of the ground and climate programs is in [docs/bridge.md](../docs/bridge.md#terrain-tables).

## Checks

This package has no tests of its own. From the repository root:

```sh
bun truth-pack/server-numbers/score.ts --family worldgen          # answers from the game's own classes: biomes, noise, features, structures, terrain
bun truth-pack/server/score.ts --family terrain                   # a new world's chunks, as a stock server sent them
blood test                                                        # the server's use of this package with it
```

`GroundCheck.java`, `FeatureCheck.java` and `OtherWorldsCheck.java` in `oracle/` have the game itself make chunks without a server and write them to a file. They do not compare anything, and the repository holds no program that reads those files.
