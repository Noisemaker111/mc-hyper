# `blood-worldgen`

100% pure-Blood (`v0.0.19`, zero C FFI, zero JVM) SIMD Minecraft 1.21.1 Overworld & Nether (`DIM-1`) terrain, subterranean biome, multi-chunk structure, lighting, and Anvil `.mca` world generator.

## Modules

- [`rng.blood`](rng.blood): Bit-exact Minecraft 1.21.1 RFC 1321 MD5 (`RandomSupport.seedFromHashOf`), `Xoroshiro128++` (`XoroshiroRandomSource` + `XoroshiroPositionalFactory`), `Mth.getSeed`, and 48-bit `LegacyRandomSource` (`WorldgenRandom` decoration/feature seeds) — verified bit-for-bit against HotSpot JDK 25.
- [`noise_router.blood`](noise_router.blood): Bit-exact `ImprovedNoise` (16-entry gradient table, quintic fade, Fisher-Yates permutation), multi-octave `PerlinNoise`, `NormalNoise` (Double Perlin), 4-lane `std.simd.f64x4` vertical noise evaluation (`noise_4y_simd`), and SIMD `4×4×4` chunk noise cell trilinear interpolation (`interpolate_cell_4x4x4_simd`).
- [`biomes.blood`](biomes.blood): 6-parameter Overworld climate (`temperature`, `humidity`, `continentalness`, `erosion`, `depth`, `weirdness` + `peaks_and_valleys`), terrain elevation/factor/jaggedness splines, 15 surface Overworld biomes, 3 subterranean cave biomes (`dripstone_caves`, `lush_caves`, `deep_dark` via `classify_biome_3d`), and 5 Nether biomes (`nether_wastes`, `crimson_forest`, `warped_forest`, `soul_sand_valley`, `basalt_deltas` via exact Vanilla nearest-climate-point distance).
- [`terrain.blood`](terrain.blood): Full `16×384×16` (`y = -64..319`, sea level `y = 63`) 3D terrain with cheese & spaghetti caves, ocean/river/perched waterfill, deep lava aquifers (`y <= -54`), bedrock floor gradient, deepslate transition (`y < 0` + `0..7` ramp), biome surface rules, all 7 Overworld ore veins (stone + deepslate variants), and oak/birch/spruce/jungle/acacia trees. Zero hot-loop heap allocations enforced by `@budget(max_heap_allocs: 0)`.
- [`caves.blood`](caves.blood): Zero-alloc subterranean cave features — `dripstone_caves` (`dripstone_block`, hanging stalactites & standing stalagmites of `pointed_dripstone`), `lush_caves` (`moss_block`, `moss_carpet`, `azalea`, `flowering_azalea`, terraced `clay`/`water` pools, `big_dripleaf`, hanging glow-berry `cave_vines`, `spore_blossom`), `deep_dark` (`sculk`, `sculk_vein`, `sculk_catalyst`, `sculk_sensor`, `sculk_shrieker`), layered amethyst geodes (`smooth_basalt` -> `calcite` -> `amethyst_block`/`budding_amethyst` + `amethyst_cluster`), and underground lava/water springs.
- [`structures.blood`](structures.blood): Deterministic, lock-free multi-chunk Overworld structures using exact Vanilla `RandomSpreadStructurePlacement` cell-grid + salt hashing (`Plains Villages` with well, bell, dirt paths, street lamps, oak/cobblestone cottages, wheat/carrot farms; `Ruined Portals` with obsidian/crying obsidian/netherrack/magma/gold + loot chest; `Desert Temples` with twin towers, terracotta glyphs, hidden TNT pressure-plate trap & 4 loot chests; `Pillager Outposts` with cobblestone/dark-oak watchtower & loot chest) emitting valid `block_entities` (`minecraft:chest` with Vanilla `LootTable`/`LootTableSeed`, `minecraft:furnace`, `minecraft:bell`).
- [`nether.blood`](nether.blood): Pure-Blood 1.21.1 Nether (`DIM-1`) generator (`yPos = 0`, 16 sections `Y = 0..15`, bedrock floor `y = 0..4` & ceiling `y = 123..127`, `y = 31` lava ocean, open Nether roof `y = 128..255`) with SIMD `f64x4` 3D caverns across all 5 Nether biomes, glowstone clusters, huge crimson/warped fungi, bone fossils, and `nether_quartz_ore`/`nether_gold_ore`/`ancient_debris` veins (`@budget(max_heap_allocs: 0)`).
- [`lighting.blood`](lighting.blood): Zero-alloc `SkyLight` (Overworld vertical column pass + 6-neighbor BFS flood-fill) and `BlockLight` (Overworld & Nether emitters: lava, glowstone, shroomlight, torches, lanterns, glow berries, crying obsidian, fire, soul fire, magma, amethyst clusters, sculk) packing directly into standard 2,048-byte Anvil nibble arrays.
- [`anvil_out.blood`](anvil_out.blood): `blood-server` / `blood-anvil`-compatible `PalettedSection` packing, direct zero-DOM 1.21.1 binary NBT writer (`DataVersion = 3955`, `isLightOn = 1`, `sections` with `block_states`, `biomes`, `BlockLight`, `SkyLight`, `Heightmaps`, and `block_entities`), parallel `PoolTasks` multi-region Zlib `.mca` writer for Overworld (`region/r.*.mca`) & Nether (`DIM-1/region/r.*.mca`) + GZip `level.dat`, and built-in verifier.
- [`main.blood`](main.blood): CLI (`bench`, `gen-world`, `verify`) supporting `--dimension overworld|nether`.
- [`worldgen_tests.blood`](worldgen_tests.blood): Scrubbed release test suite (`BLOOD_RT_SCRUB=1 blood test --release`, 11 tests).

## Usage (Linux `dev-box`, Blood `0.0.19`)

```sh
cd blood-worldgen
blood check --all-errors
blood lint rng.blood noise_router.blood biomes.blood terrain.blood caves.blood structures.blood nether.blood lighting.blood anvil_out.blood main.blood worldgen_tests.blood
BLOOD_RT_SCRUB=1 blood test --release
blood build -o mchyper-worldgen

# Single-thread & PoolTasks multi-core benchmarks (Overworld & Nether)
./mchyper-worldgen bench --seed 123456789 --chunks 1024 --dimension overworld
./mchyper-worldgen bench --seed 123456789 --chunks 1024 --dimension nether

# Generate 33x33 (1,089 chunks, 4 .mca regions) Overworld + Nether (DIM-1) + level.dat and verify
./mchyper-worldgen gen-world --seed 123456789 --radius 16 --out /tmp/test-world --dimension overworld --verify
./mchyper-worldgen gen-world --seed 123456789 --radius 16 --out /tmp/test-world --dimension nether --verify
```

## Measured Performance (`dev-box`, 8 cores, Blood `0.0.19`)

| Workload | Threads | Throughput | Latency / Chunk | Hot Allocs | Peak RSS |
|---|---:|---:|---:|---:|---:|
| Overworld full gen (`1,024` chunks: terrain + caves/geodes/springs + structures + SkyLight/BlockLight) | 1 | **511.6 chunks/s** | **1.955 ms** | 0 | 6.46 MB |
| Overworld full gen (`PoolTasks`, `1,024` chunks) | 8 | **1,879.6 chunks/s** | **0.532 ms** | 0 | 6.46 MB |
| Nether full gen (`1,024` chunks: 3D caverns + 5 biomes + glowstone/fungi/ores + BlockLight) | 1 | **756.8 chunks/s** | **1.321 ms** | 0 | 5.62 MB |
| Nether full gen (`PoolTasks`, `1,024` chunks) | 8 | **2,797.2 chunks/s** | **0.357 ms** | 0 | 5.62 MB |
| End-to-end Overworld `gen-world` (`1,089` chunks / 4 regions + NBT + Sky/BlockLight + Zlib + disk) | 8 | **1,036.6 chunks/s** | **0.965 ms** | — | 11.75 MB |
| End-to-end Nether `gen-world` (`1,089` chunks / 4 `DIM-1` regions + NBT + BlockLight + Zlib + disk) | 8 | **1,579.4 chunks/s** | **0.633 ms** | — | 13.74 MB |

- Release binary size: **912,656 bytes (891.3 KiB)**.
- `blood-anvil` cross-decode (`decode_chunk_1_21_1` DOM + `decode_chunk_1_21_1_bytes` streaming, exact checksum parity):
  - Overworld (4 regions, 1,089 chunks, 26,136 sections, 35,957,802 non-air blocks, 26,136/26,136 `SkyLight` & `BlockLight` 2,048-byte nibble arrays, 5 structure `block_entities`): **0 errors**.
  - Nether `DIM-1` (4 regions, 1,089 chunks, 17,424 sections, 20,300,469 non-air blocks, all 5 Nether biomes, 17,424/17,424 `BlockLight` 2,048-byte nibble arrays): **0 errors**.
