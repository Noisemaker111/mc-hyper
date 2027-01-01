# blood-worldgen

This is the older of the two world generators here. Its ground, caves, biomes and several structures are approximations written by hand, so a world it makes alone is not the world Minecraft 1.21.1 makes for the same seed. [`blood-overworld`](../blood-overworld/README.md) is the one derived from the game's own data, and the server builds its worlds with that.

Two things here are still in use by the server:

- **Strongholds, ocean monuments and woodland mansions.** `blood-overworld` does not have them yet, so the server adds this package's on top (`blood-server/mc-world/worldgen_bridge.blood`). They are hand-written shapes, not the game's buildings.
- **Shared parts that `blood-overworld` and the server call:** random numbers, Perlin noise, the block-state table, the reader for Mojang's server jar, and structure templates.

Everything else runs only in this package's own command-line tool and tests. The code is Blood with no C. It reads structure templates from a 1.21.1 server jar you supply, and no Mojang file is copied into Git.

## Files

- `rng.blood`: the game's random sources (`Xoroshiro128++`, `LegacyRandomSource`), `Mth.getSeed`, and the MD5 seeding of named randoms. The tests hold values recorded from Java.
- `noise_router.blood`: `ImprovedNoise`, `PerlinNoise`, `NormalNoise`, and this package's own terrain noise.
- `blockstates_1211.blood`: every 1.21.1 block state by number, with its properties, rotation, mirroring and light. `block_props.blood` changes one property.
- `jar_reader.blood`, `nbt_template.blood`, `jigsaw.blood`: open a server jar (also the outer bundler jar), read `.nbt` templates and template pools, and join jigsaw pieces. Zombie villages are not loaded, and only some template processors are applied.
- `structures.blood`: Overworld structures.
  - Built from the jar's templates: trial chambers, villages, pillager outposts, ancient cities, ruined portals and igloos.
  - Written by hand: desert temples, strongholds, mineshafts, ocean monuments, woodland mansions and swamp huts. Without a jar, ruined portals, outposts, ancient cities and igloos fall back to hand-written ones too.
- `anchors.blood`: the height and biome a structure stands on. The server supplies these from the real ground.
- `biomes.blood`, `terrain.blood`, `caves.blood`, `nether.blood`, `end.blood`: this package's own biomes, ground, plants, ores and caves for the three dimensions. Nether fortresses, bastions and End cities are written by hand here; the server uses `blood-overworld`'s instead.
- `lighting.blood`: sky and block light, and passing it across chunk borders.
- `anvil_out.blood`: writes region files and `level.dat`, and reads them back to check them.

When the server uses this package, `ChunkScratch.ground_given` is set. The ground, features and every structure but the three above are then skipped, because `blood-overworld` has already placed the game's.

## The tool

From the repository root:

```sh
blood build worldgen.main --release -o mchyper-worldgen

./mchyper-worldgen gen-world --seed 42 --radius 16 --out /tmp/world --dimension overworld --verify
./mchyper-worldgen verify --dir /tmp/world --dimension overworld
./mchyper-worldgen audit-seams --dir /tmp/world --dimension overworld
```

- `--dimension` is `overworld`, `nether` or `end`; anything else means `overworld`.
- `--radius R` makes the chunks around `--center-cx` and `--center-cz`. `--size N` makes N by N chunks starting there instead.
- An Overworld `gen-world` needs the server jar: `--jar <path>`, `MC_1211_SERVER_JAR`, or `~/.mmt/mc-hyper/vanilla/1.21.1/server.jar`.
- `verify` decodes every chunk again. `audit-seams` looks for light that does not match across chunk borders. Both exit 2 when something is wrong. They check the files, not likeness to Minecraft.

No mobs are placed.

## Tests

`blood test worldgen` from the repository root, with the server jar at one of the places above. Chunks are made in parallel, and one test checks that the files come out the same with one thread as with many.

A change to the three structures the server uses, or to the shared parts, changes the server's worlds. Check it with the `worldgen` families of the [server's numbers](../truth-pack/server-numbers/README.md) too.
