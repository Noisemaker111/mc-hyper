# `blood-worldgen`

100% pure-Blood (`v0.0.19`, zero C FFI, zero JVM) SIMD Minecraft 1.21.1 full 3-dimension (**Overworld**, **Nether `DIM-1`**, and **The End `DIM1`**) terrain, subterranean biome, multi-chunk structure, cross-chunk border lighting, and Anvil `.mca` world generator.

## Modules

- [`rng.blood`](rng.blood): Bit-exact Minecraft 1.21.1 RFC 1321 MD5 (`RandomSupport.seedFromHashOf`), `Xoroshiro128++` (`XoroshiroRandomSource` + `XoroshiroPositionalFactory`), `Mth.getSeed`, and 48-bit `LegacyRandomSource` (`WorldgenRandom` decoration/feature seeds) — verified bit-for-bit against HotSpot JDK 25.
- [`noise_router.blood`](noise_router.blood): Bit-exact `ImprovedNoise` (16-entry gradient table, quintic fade, Fisher-Yates permutation), multi-octave `PerlinNoise`, `NormalNoise` (Double Perlin), 4-lane `std.simd.f64x4` vertical noise evaluation (`noise_4y_simd`), and SIMD `4×4×4` chunk noise cell trilinear interpolation (`interpolate_cell_4x4x4_simd`).
- [`biomes.blood`](biomes.blood): 6-parameter Overworld climate (`temperature`, `humidity`, `continentalness`, `erosion`, `depth`, `weirdness` + `peaks_and_valleys`), terrain elevation/factor/jaggedness splines, **all 53/53 authentic 1.21.1 Overworld biomes** (50 surface biomes including `beach`, `stony_shore`, `snowy_beach`, `frozen_river`, `warm_ocean`, `lukewarm_ocean`, `deep_lukewarm_ocean`, `cold_ocean`, `deep_cold_ocean`, `frozen_ocean`, `deep_frozen_ocean`, `mushroom_fields`, `meadow`, `cherry_grove`, `grove`, `snowy_slopes`, `jagged_peaks`, `frozen_peaks`, `mangrove_swamp`, `dark_forest`, `sunflower_plains`, `flower_forest`, `old_growth_birch_forest`, `old_growth_pine_taiga`, `old_growth_spruce_taiga`, `snowy_taiga`, `ice_spikes`, `bamboo_jungle`, `sparse_jungle`, `savanna_plateau`, `windswept_savanna`, `wooded_badlands`, `eroded_badlands`, `windswept_forest`, `windswept_gravelly_hills` + 3 subterranean cave biomes `dripstone_caves`, `lush_caves`, `deep_dark` via `classify_biome_3d`), 5 Nether biomes (`nether_wastes`, `crimson_forest`, `warped_forest`, `soul_sand_valley`, `basalt_deltas`), and 5 End biomes (`the_end`, `end_highlands`, `end_midlands`, `small_end_islands`, `end_barrens`) — **63/63 gameplay biomes** total.
- [`terrain.blood`](terrain.blood): Full `16×384×16` (`y = -64..319`, sea level `y = 63`) 3D terrain with cheese & spaghetti caves, ocean/river/perched waterfill, deep lava aquifers (`y <= -54`), bedrock floor gradient, deepslate transition (`y < 0` + `0..7` ramp), biome surface rules across all 50 surface biomes (pink `cherry_grove` trees & `pink_petals`, `mangrove_swamp` `mud`/`mangrove_roots`/`muddy_mangrove_roots`, `warm_ocean` coral reefs + glowing `sea_pickle`s, `frozen_ocean` `packed_ice`/`blue_ice` icebergs, `ice_spikes`, `mushroom_fields` `mycelium` + giant mushrooms, `meadow`/`flower_forest` wildflowers, `bamboo_jungle`, `dark_forest`, `old_growth_*_taiga` `podzol`/`coarse_dirt`, `snowy_taiga`, beaches & stony shores), and all 7 Overworld ore veins. Zero hot-loop heap allocations enforced by `@budget(max_heap_allocs: 0)`.
- [`caves.blood`](caves.blood): Zero-alloc subterranean cave features — `dripstone_caves`, `lush_caves`, `deep_dark`, layered amethyst geodes (`smooth_basalt` -> `calcite` -> `amethyst_block`/`budding_amethyst` + `amethyst_cluster`), and underground lava/water springs.
- [`structures.blood`](structures.blood): Deterministic, lock-free multi-chunk Overworld structures using exact Vanilla `RandomSpreadStructurePlacement` & 8-ring `ConcentricRingsStructurePlacement`:
  - `Plains Villages` (well, bell, dirt paths, street lamps, oak/cobblestone cottages, wheat/carrot farms)
  - `Ruined Portals` (obsidian/crying obsidian/netherrack/magma/gold + loot chest)
  - `Desert Temples` (twin towers, terracotta glyphs, hidden TNT pressure-plate trap & 4 loot chests)
  - `Pillager Outposts` (cobblestone/dark-oak watchtower & loot chest)
  - `Strongholds` (128 across 8 concentric rings: weathered stone-brick corridors with `iron_bars`/`iron_door`, two-story `bookshelf` Library with mezzanine & cobwebs, and End Portal room with 12 `end_portal_frame`s over `3×3` lava + `minecraft:silverfish` spawner)
  - `Mineshafts` (underground oak/dark-oak timber support tunnels, `rail` tracks, `torch`es, `chain`s, cave-spider `cobweb`s + `minecraft:cave_spider` spawner, and abandoned mineshaft loot chests)
- [`nether.blood`](nether.blood): Pure-Blood 1.21.1 Nether (`DIM-1`) generator (`yPos = 0`, 16 sections `Y = 0..15`, bedrock floor `y = 0..4` & ceiling `y = 123..127`, `y = 31` lava ocean, open Nether roof `y = 128..255`) with SIMD `f64x4` 3D caverns across all 5 Nether biomes, glowstone clusters, huge crimson/warped fungi, bone fossils, and `nether_quartz_ore`/`nether_gold_ore`/`ancient_debris` veins (`@budget(max_heap_allocs: 0)`).
- [`end.blood`](end.blood): Pure-Blood 1.21.1 The End (`DIM1`) generator (`yPos = 0`, 16 sections `Y = 0..15`, `y = 0..255`): central `the_end` floating main island (`r ~ 100`), 10 circular obsidian pillars with `iron_bars` cages on the 2 shortest pillars + bedrock/fire plinths, central bedrock exit fountain (`end_portal` + torches), outer `end_gateway` portal, 1,000-block void gap (`r = 120..1000`), and outer SIMD `f64x4` 3D floating islands (`end_highlands`, `end_midlands`, `small_end_islands`, `end_barrens`) with branching `chorus_plant`/`chorus_flower` trees and multi-chunk End City towers (`purpur_block`, `purpur_pillar`, `purpur_stairs`, `purpur_slab`, `end_stone_bricks`, `magenta_stained_glass`, `end_rod` light sources, and `minecraft:chests/end_city_treasure` loot chests; `@budget(max_heap_allocs: 0)`).
- [`lighting.blood`](lighting.blood): Zero-alloc `SkyLight` (Overworld vertical column pass + 6-neighbor BFS) and `BlockLight` (Overworld, Nether & End emitters including `end_rod`, `end_portal`, `end_gateway`, `lava`, `glowstone`, `shroomlight`, `torch`, `lantern`, `fire`) + fast alias-free cross-chunk border light face extract/apply (`extract_light_face_x/z`, `apply_light_face_x/z`) and 2,048-byte Anvil nibble packing.
- [`anvil_out.blood`](anvil_out.blood): `blood-server` / `blood-anvil`-compatible `PalettedSection` packing, direct zero-DOM 1.21.1 binary NBT writer (`DataVersion = 3955`, `isLightOn = 1`, `sections` with `block_states`, `biomes`, `BlockLight`, `SkyLight`, `Heightmaps`, and `block_entities` including `LootTable` chests & `SpawnData` `mob_spawner`s), parallel `PoolTasks` 2-row sliding-window cross-chunk border relighting + multi-region Zlib `.mca` writer for Overworld (`region/r.*.mca`), Nether (`DIM-1/region/r.*.mca`), and End (`DIM1/region/r.*.mca`) + GZip `level.dat`, and built-in verifier.
- [`main.blood`](main.blood): CLI (`bench`, `gen-world`, `verify`) supporting `--dimension overworld|nether|end` and `--center-cx`/`--center-cz`.
- [`worldgen_tests.blood`](worldgen_tests.blood): Scrubbed release test suite (`BLOOD_RT_SCRUB=1 blood test --release`, 15 tests covering all 53 Overworld + 5 Nether + 5 End biomes, sub-biome block features, structures, lighting, zero-alloc gates, and `.mca` round-trips).
- [`bench_vs_mojang.ts`](bench_vs_mojang.ts): Reproducible paired same-machine world-generation benchmark comparing `mchyper-worldgen gen-world` head-to-head against stock Mojang `1.21.1/server.jar` (OpenJDK 25, `-Xms512M -Xmx2G`) generating identical fresh spawn chunk radii with matching seed and real `.mca` + `level.dat` disk writes.

## Usage (Linux `dev-box`, Blood `0.0.19`)

```sh
cd blood-worldgen
blood check --all-errors
blood lint rng.blood noise_router.blood biomes.blood terrain.blood caves.blood structures.blood nether.blood end.blood lighting.blood anvil_out.blood main.blood worldgen_tests.blood
BLOOD_RT_SCRUB=1 blood test --release
blood build -o mchyper-worldgen

# Single-thread & PoolTasks multi-core benchmarks (Overworld, Nether, The End)
./mchyper-worldgen bench --seed 123456789 --chunks 1024 --dimension overworld
./mchyper-worldgen bench --seed 123456789 --chunks 1024 --dimension nether
./mchyper-worldgen bench --seed 123456789 --chunks 1024 --dimension end

# Generate 33x33 (1,089 chunks, 4 .mca regions) with seamless cross-chunk border relight & verify
./mchyper-worldgen gen-world --seed 123456789 --radius 16 --out /tmp/test-world --dimension overworld --verify
./mchyper-worldgen gen-world --seed 123456789 --radius 16 --out /tmp/test-world --dimension nether --verify
./mchyper-worldgen gen-world --seed 123456789 --radius 16 --out /tmp/test-world --dimension end --verify
./mchyper-worldgen gen-world --seed 123456789 --radius 16 --center-cx 80 --center-cz 0 --out /tmp/test-end-outer --dimension end --verify

# Paired same-machine benchmark vs Stock Mojang 1.21.1/server.jar (OpenJDK 25)
bun ./bench_vs_mojang.ts --blood-bin ./mchyper-worldgen --mojang-jar /srv/t3/.mmt/mc-hyper/vanilla/1.21.1/server.jar --seed 123456789 --radius 12
```

## Paired Same-Machine Benchmark vs Stock Mojang `1.21.1/server.jar` (`dev-box`, Intel Xeon E3-1270 v6 8 threads, OpenJDK 25)

Measured sequentially on `dev-box` with `bench_vs_mojang.ts` generating a fresh `25×25` (`radius=12`, `625` target chunks) and `19×19` (`radius=9`, `361` target chunks) Overworld (`seed=123456789`) written to `.mca` + `level.dat` on disk. Mojang's bundler JAR is pre-unpacked before timing (so one-time ZIP extraction is excluded), `max-tick-time=-1` prevents Mojang's 60s tick watchdog from killing large `forceload` flushes, and kernel peak RSS (`Maximum resident set size`) is measured via `/usr/bin/time -v`.

| Metric (`seed=123456789`, `25×25` = `625` target chunks) | `mchyper-worldgen` (Pure Blood 0.0.19) | Stock Mojang `1.21.1/server.jar` (OpenJDK 25, `-Xms512M -Xmx2G`) | Ratio |
|---|---:|---:|---:|
| Written `.mca` chunks (`Status: minecraft:full` / proto halo) | **625 full** (`0` proto) | 841 full (`+ 1,760` proto halo = 2,601 slots) | — |
| Total wall-clock time (process start -> disk `.mca` + `level.dat`) | **844.7 ms** | 101,013.2 ms (`101.0 s`) | **119.6× faster** |
| Pure worldgen + flush time (excl. Mojang's `19,857.5 ms` JVM boot) | **834.3 ms** | 81,155.7 ms (`81.2 s`) | **97.3× faster** |
| Throughput (`minecraft:full` chunks/sec, total wall) | **739.9 ch/s** (`1.352 ms/ch`) | 8.3 ch/s (`120.111 ms/ch`) | **89.1× higher** |
| Throughput (`minecraft:full` chunks/sec, gen+flush only) | **749.1 ch/s** (`1.335 ms/ch`) | 10.4 ch/s (`96.499 ms/ch`, or `32.0` incl. proto halo) | **72.0× higher** |
| Peak RSS (`VmHWM`, kernel `/usr/bin/time -v`) | **38.25 MiB** | 1,096.71 MiB | **28.7× smaller** |
| Disk `.mca` size (`4` regions) | **2.54 MiB** | 14.43 MiB | **5.7× smaller** |
| Binary / runtime footprint | **1.03 MiB** native binary (`0` JVM) | 49.24 MiB `server.jar` + OpenJDK 25 | **47.8× smaller JAR** |

- Paired `19×19` (`radius=9`, `361` target chunks, same seed under higher shared-host load): `mchyper-worldgen` **1,880 ms** wall (`361` full chunks, **32.0 MiB** peak RSS, **1.46 MiB** `.mca`) vs Stock Mojang **86,073.5 ms** wall (**41,316 ms** gen+flush excl. **44,757.5 ms** JVM boot, `529` full + `1,496` proto chunks, **1,177.68 MiB** peak RSS — **36.8× smaller RSS**, **22.1× faster gen+flush**, **45.8× faster wall**).
- **Honest scope differences**: Stock Mojang `1.21.1/server.jar` bootstraps the full Java dedicated server (JVM + datapack/registry initialization, full Mojang `DensityFunction` router, full Jigsaw structure pools, entity/mob spawning, fluid/block scheduled ticks, and writes an extra ~12-chunk partial proto-chunk halo around forced full chunks). `mchyper-worldgen` is a standalone pure-Blood native generator (SIMD `f64x4` 3D terrain/caves/aquifers, all 53 Overworld biomes + subterranean caves, 7 ores, 6 deterministic multi-chunk structures with loot chests & spawners, SkyLight/BlockLight + cross-chunk border relight, heightmaps, Zlib `.mca` + `level.dat`, with zero JVM, zero entity spawning, and no Jigsaw pools).

## Measured Performance (`dev-box`, 8 cores, Blood `0.0.19`)

| Workload | Threads | Throughput | Latency / Chunk | Hot Allocs | Peak RSS |
|---|---:|---:|---:|---:|---:|
| Overworld full gen (`1,024` chunks: terrain + caves/geodes + villages/portals/temples/outposts/strongholds/mineshafts + Sky/BlockLight) | 1 | **517.9 chunks/s** | **1.931 ms** | 0 | 6.32 MB |
| Overworld full gen (`PoolTasks`, `1,024` chunks) | 8 | **2,138.5 chunks/s** | **0.468 ms** | 0 | 6.32 MB |
| Nether full gen (`1,024` chunks: 3D caverns + 5 biomes + glowstone/fungi/ores + BlockLight) | 1 | **759.6 chunks/s** | **1.317 ms** | 0 | 5.62 MB |
| Nether full gen (`PoolTasks`, `1,024` chunks) | 8 | **3,117.6 chunks/s** | **0.321 ms** | 0 | 5.62 MB |
| The End full gen (`1,024` outer island chunks: 3D islands + 4 outer biomes + chorus + End Cities + BlockLight) | 1 | **3,230.3 chunks/s** | **0.310 ms** | 0 | 5.50 MB |
| The End full gen (`PoolTasks`, `1,024` outer island chunks) | 8 | **11,293.2 chunks/s** | **0.089 ms** | 0 | 5.50 MB |
| End-to-end Overworld `gen-world` (`1,089` chunks / 4 regions + cross-chunk border relight + NBT + Zlib + disk) | 8 | **963.7 chunks/s** | **1.038 ms** | — | 48.88 MB |
| End-to-end Nether `gen-world` (`1,089` chunks / 4 `DIM-1` regions + cross-chunk border relight + NBT + Zlib + disk) | 8 | **1,574.0 chunks/s** | **0.635 ms** | — | 37.00 MB |
| End-to-end End Central `gen-world` (`1,089` chunks / 4 `DIM1` regions + cross-chunk border relight + NBT + Zlib + disk) | 8 | **4,964.5 chunks/s** | **0.201 ms** | — | 35.00 MB |
| End-to-end End Outer `gen-world` (`1,089` chunks @ `(80,0)` / 4 `DIM1` regions + cross-chunk border relight + NBT + Zlib + disk) | 8 | **3,267.2 chunks/s** | **0.306 ms** | — | 33.50 MB |

- Release binary size (53 Overworld + 5 Nether + 5 End = 63 biomes): **1,076,008 bytes (1.03 MiB)**.
- `blood-anvil` 53-biome Overworld cross-decode (`decode_chunk_1_21_1` DOM + `decode_chunk_1_21_1_bytes` streaming, 100% parity) + voxel-by-voxel cross-chunk seam audit (`33×33` = `1,089` chunks, `26,136` sections, `76` distinct 1.21.1 block types, `2,112` X+Z chunk seams): **0 decode errors, 0 parity errors, 0 SkyLight seam errors, 0 BlockLight seam errors**.
- `blood-anvil` 3-dimension cross-decode (`decode_chunk_1_21_1` DOM + `decode_chunk_1_21_1_bytes` streaming, 100% checksum parity) + voxel-by-voxel cross-chunk seam audit (`8,448` X+Z chunk seams across `16` `.mca` regions):
  - Overworld (4 regions, 1,089 chunks, 26,136 sections, 35,954,351 non-air blocks, 70 block types, 26 block entities incl. 7 mob spawners, 26,136/26,136 `SkyLight` & `BlockLight`, 2,112 seams, 88,966 cross-lit block voxels): **0 decode errors, 0 SkyLight seam errors, 0 BlockLight seam errors**.
  - Nether `DIM-1` (4 regions, 1,089 chunks, 17,424 sections, 20,300,469 non-air blocks, all 5 Nether biomes, 17,424/17,424 `BlockLight`, 2,112 seams, 689,316 cross-lit block voxels): **0 decode errors, 0 BlockLight seam errors**.
  - The End `DIM1` Central (4 regions, 1,089 chunks, 17,424 sections, 867,341 non-air blocks, main island + 10 obsidian pillars + cages + exit fountain + `end_gateway` + 1,000-block void gap, 17,424/17,424 `BlockLight`, 2,112 seams, 4,983 cross-lit block voxels): **0 decode errors, 0 BlockLight seam errors**.
  - The End `DIM1` Outer (`center=(80,0)`, 4 regions, 1,089 chunks, 17,424 sections, 5,904,382 non-air blocks, all 4 outer End biomes + branching chorus trees + End City towers + 2 treasure chest block entities, 17,424/17,424 `BlockLight`, 2,112 seams, 1,142 cross-lit block voxels): **0 decode errors, 0 BlockLight seam errors**.
