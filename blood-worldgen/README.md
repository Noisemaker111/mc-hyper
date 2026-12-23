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
  - `Ocean Monuments` (Deep Ocean biomes: prismarine / prismarine brick / dark prismarine pyramid & arches, glowing `sea_lantern`s, wet sponge room, and `2×2×2` gold block core)
  - `Ancient Cities` (Deep Dark `y = -51`: deepslate brick/tile city corridors, gray wool paths, `soul_lantern`s, `sculk_shrieker`s/`sculk_sensor`s, `50`-block `reinforced_deepslate` central portal frame, and 4 `minecraft:chests/ancient_city` loot chests)
  - `Trial Chambers` (Underground `y = -30..-10`: copper/tuff combat atrium with elevated grates/catwalks, oxidized & waxed copper bulbs light 15, tuff brick corridors, 6 `minecraft:trial_spawner`s, 4 `minecraft:vault`s, and 4 `minecraft:chests/trial_chambers/reward` loot chests)
  - `Woodland Mansions` (Dark Forest biomes: 3-story dark oak & cobblestone mansion, red/white/gray carpet corridors, library bookshelves, torches/lanterns, and 4 `minecraft:chests/woodland_mansion` loot chests)
  - `Igloos` (Snowy Plains/Taiga/Slopes: snow dome with ice windows & carpet + hidden `oak_trapdoor` ladder shaft descending to a weathered stone-brick basement with `minecraft:brewing_stand`, `cauldron`, `iron_bars`, and `minecraft:chests/igloo_chest`)
  - `Swamp Huts` (Swamp & Mangrove Swamp biomes: elevated spruce cabin on 4 oak-log stilts with `cauldron`, `crafting_table`, `flower_pot`, and torch)
- [`nether.blood`](nether.blood): Pure-Blood 1.21.1 Nether (`DIM-1`) generator (`yPos = 0`, 16 sections `Y = 0..15`, bedrock floor `y = 0..4` & ceiling `y = 123..127`, `y = 31` lava ocean, open Nether roof `y = 128..255`) with SIMD `f64x4` 3D caverns across all 5 Nether biomes, glowstone clusters, huge crimson/warped fungi, bone fossils, `nether_quartz_ore`/`nether_gold_ore`/`ancient_debris` veins, and multi-chunk **Nether Fortresses** (nether brick bridges, pillars anchored to lava ocean floor, `minecraft:blaze` spawner balcony, `nether_wart` stairwell, and `minecraft:chests/nether_bridge` chests) + **Bastion Remnants** (polished/cracked/gilded blackstone courtyards, `polished_basalt` pillars, `soul_lantern`s, `minecraft:magma_cube` spawner, 14-block gold treasure room, and `minecraft:chests/bastion_treasure` + `bastion_other` chests; `@budget(max_heap_allocs: 0)`).
- [`end.blood`](end.blood): Pure-Blood 1.21.1 The End (`DIM1`) generator (`yPos = 0`, 16 sections `Y = 0..15`, `y = 0..255`): central `the_end` floating main island (`r ~ 100`), 10 circular obsidian pillars with `iron_bars` cages on the 2 shortest pillars + bedrock/fire plinths, central bedrock exit fountain (`end_portal` + torches), outer `end_gateway` portal, 1,000-block void gap (`r = 120..1000`), and outer SIMD `f64x4` 3D floating islands (`end_highlands`, `end_midlands`, `small_end_islands`, `end_barrens`) with branching `chorus_plant`/`chorus_flower` trees and multi-chunk End City towers (`purpur_block`, `purpur_pillar`, `purpur_stairs`, `purpur_slab`, `end_stone_bricks`, `magenta_stained_glass`, `end_rod` light sources, and `minecraft:chests/end_city_treasure` loot chests; `@budget(max_heap_allocs: 0)`).
- [`lighting.blood`](lighting.blood): Zero-alloc `SkyLight` (Overworld vertical column pass + 6-neighbor BFS) and `BlockLight` (Overworld, Nether & End emitters including oxidized/waxed `copper_bulb` light 15, `vault`, `trial_spawner`, `end_rod`, `end_portal`, `end_gateway`, `lava`, `glowstone`, `shroomlight`, `torch`, `lantern`, `fire`) + fast alias-free cross-chunk border light face extract/apply (`extract_light_face_x/z`, `apply_light_face_x/z`) and 2,048-byte Anvil nibble packing.
- [`anvil_out.blood`](anvil_out.blood): Direct zero-DOM, zero-alloc-scratch 1.21.1 binary NBT writer (`DataVersion = 3955`, `isLightOn = 1`, `sections` with `block_states`, `biomes`, `BlockLight`, `SkyLight`, `Heightmaps`, and `block_entities` including `LootTable` chests, `SpawnData` `mob_spawner`s, `trial_spawner`s, `vault`s & `brewing_stand`s), deterministic `std.tasks.PoolTasks` band-parallel 2-row sliding-window cross-chunk border relighting (even/odd global pair schedule guaranteeing bit-identical `.mca` BLAKE3 & SHA-256 across `BLOOD_THREADS=1..N` and across Linux & Windows) + multi-region Zlib `.mca` writer for Overworld (`region/r.*.mca`), Nether (`DIM-1/region/r.*.mca`), and End (`DIM1/region/r.*.mca`) + GZip `level.dat`, built-in verifier, and disk-backed voxel-by-voxel lighting seam auditor (`audit_world_seams_dim`).
- [`main.blood`](main.blood): CLI (`bench`, `gen-world`, `verify`, `audit-seams`) supporting `--dimension overworld|nether|end`, `--size N` (`0..N-1` full region bounds), `--radius R`, and `--center-cx`/`--center-cz`.
- [`worldgen_tests.blood`](worldgen_tests.blood): Scrubbed release test suite (`BLOOD_RT_SCRUB=1 blood test --release`, 19 tests covering all 53 Overworld + 5 Nether + 5 End biomes, sub-biome block features, all 15 iconic multi-chunk structures incl. Trial Chambers, Woodland Mansions, Igloos, Swamp Huts, Nether Fortresses, Bastion Remnants, Ocean Monuments & Ancient Cities, lighting, zero-alloc gates, `.mca` round-trips, disk voxel seam audit, and `1T == PoolTasks` BLAKE3 determinism).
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

Measured sequentially on `dev-box` with `bench_vs_mojang.ts` (`BLOOD_THREADS=8`, `seed=123456789`) generating fresh `25×25` (`radius=12`, `625` target chunks) and `32×32` (`size=32`, `1,024` full region chunks) worlds in **Overworld** and **Nether (`DIM-1`)** written to real `.mca` + `level.dat` on disk. Mojang's bundler JAR is pre-unpacked before timing, `max-tick-time=-1` prevents Mojang's tick watchdog from killing large `forceload` flushes, and kernel peak RSS (`Maximum resident set size`) is measured via `/usr/bin/time -v`.

| Paired Benchmark (`seed=123456789`, `BLOOD_THREADS=8`) | `mchyper-worldgen` (Pure Blood 0.0.19) | Stock Mojang `1.21.1/server.jar` (OpenJDK 25, `-Xms512M -Xmx2G`) | Wall Speedup | Gen+Flush Speedup | Peak RSS Ratio |
|---|---:|---:|---:|---:|---:|
| **25×25 Overworld** (`625` chunks) | **574.5 ms** wall (`568.8 ms` gen · **1,087.9 ch/s** · **36.38 MiB** RSS) | 47,272.2 ms wall (`35,274.5 ms` gen · 17.8/23.8 ch/s · 1,332.52 MiB RSS · 841 full + 1,760 proto) | **82.3×** | **62.0×** | **36.6× smaller** |
| **25×25 Nether `DIM-1`** (`625` chunks) | **399.2 ms** wall (`392.7 ms` gen · **1,565.6 ch/s** · **28.09 MiB** RSS) | 39,665.2 ms wall (`23,505.8 ms` gen · 21.2/35.8 ch/s · 1,045.78 MiB RSS · 841 full + 1,760 proto) | **99.4×** | **59.9×** | **37.2× smaller** |
| **32×32 Overworld** (`1,024` full region) | **1,219.6 ms** wall (`1,212.7 ms` gen · **839.6 ch/s** · **45.63 MiB** RSS) | 68,628.3 ms wall (`55,579.5 ms` gen · 19.3/23.8 ch/s · 1,553.33 MiB RSS · 1,324 full + 2,156 proto) | **56.3×** | **45.8×** | **34.0× smaller** |
| **32×32 Nether `DIM-1`** (`1,024` full region) | **659.3 ms** wall (`653.7 ms` gen · **1,553.2 ch/s** · **32.38 MiB** RSS) | 60,026.0 ms wall (`39,686.2 ms` gen · 21.6/32.7 ch/s · 1,049.05 MiB RSS · 1,296 full + 2,068 proto) | **91.0×** | **60.7×** | **32.4× smaller** |

- **Bit-exact parallel determinism (`32×32` full region, `BLOOD_THREADS=1` vs `BLOOD_THREADS=8`, `cmp` + SHA-256 + BLAKE3):**
  - Overworld `r.0.0.mca` (`6,041,600` bytes): `3,197.0 ms` (1T) -> **`982.1 ms` (8T, 3.26×)** — identical BLAKE3 `84e64df21423be040a0f046053476dfcb05cca1b7e4cff2ae5b92e1ef8476ec8` & SHA-256 `651f94437bc30aa0195d9abca2fc83212413a41825aded69498b4046d72f484f`.
  - Nether `DIM-1/region/r.0.0.mca` (`4,317,184` bytes): `1,805.7 ms` (1T) -> **`588.8 ms` (8T, 3.07×)** — identical BLAKE3 `0f03ee16e90648483f701a637985aad3b488faa9a07eb417a5d09d3dc34df3ab` & SHA-256 `ee518ec4394231a1cbfb848c55f641257038ee6d6b86401b3a2dab0331d23ace`.
- **`mchyper-anvil scan` integrity audit:**
  - `25×25` Overworld + Nether (`1,250` chunks, `25,000` sections, `102.4M` blocks): **`corrupt_files=0 corrupt_chunks=0`** (`27.71 ms`).
  - `32×32` Overworld + Nether (`2,048` chunks, `40,960` sections, `167.8M` blocks): **`corrupt_files=0 corrupt_chunks=0`** (`43.57 ms`).
  - `65×65` Overworld + Nether (`8,450` chunks, `169,000` sections, `709.38 MiB` uncomp): **`corrupt_files=0 corrupt_chunks=0`** (`84.60 ms`, `99,876 ch/s`).
- **Phase 6 Cross-Platform Determinism, Integrity & Benchmarks (`dev-box` Linux x86-64-v3 + Windows x86-64, Blood `0.0.19`):**
  - **Staged release binaries:** Linux `/srv/t3/.cache/blood-bins/mchyper-worldgen` = **1,312,392 bytes (1.25 MiB)**, Windows `C:\Users\Jk101\.cache\blood-bins\mchyper-worldgen.exe` = **1,328,640 bytes (1.27 MiB)**.
  - **Bit-exact cross-OS & parallel determinism (`32×32` Overworld `r.0.0.mca`, `6,057,984` bytes, `39` block entities incl. `6` `trial_spawner` + `4` `vault`, `BLOOD_THREADS=1` vs `BLOOD_THREADS=8`, Linux & Windows):**
    - Identical BLAKE3 `a161558fad2105b156aa5ed8f4e3ac635f384ae8e6b8ba4876666faea3f7d5a9` & SHA-256 `fef39d160bba1afcd978a225da3973f4660c8fa9650f4be90d4243a8e18f83e8` across Linux 1T (`3,293.1 ms`, `36.25 MiB` RSS), Linux 8T (`1,074.3 ms`, `3.07×`, `45.88 MiB` RSS), Windows 1T (`2,977.5 ms`), and Windows 8T (`555.6 ms`, `5.36×`).
  - **Paired `25×25` Overworld vs Stock Mojang `1.21.1/server.jar` (`dev-box`, `BLOOD_THREADS=8`):** `1,100.8 ms` wall (`1,088.6 ms` gen, `36.25 MiB` RSS) vs `61,467.6 ms` wall (`41,590.8 ms` gen, `1,200.57 MiB` RSS) — **`55.8×` wall speedup**, **`38.2×` gen+flush speedup**, **`33.1×` smaller peak RSS**.
  - **`mchyper-anvil scan` & `audit-seams` (Phase 6):** `6,404` generated chunks across Overworld (`32×32` + `33×33`), Nether (`32×32` + `33×33`), and End Central/Outer (`33×33` × 2): **`corrupt_files=0 corrupt_chunks=0`**, and **`10,432` X+Z chunk seams audited with `sky_errors=0 block_errors=0 decode_errors=0`**.
  - **Phase 6 `bench` (`1,024` chunks, `dev-box`, `0` hot allocs):** Overworld `528.0` (1T) -> **`2,268.6 ch/s`** (`0.441 ms/ch`, `4.297×` @ 8T); Nether `749.1` (1T) -> **`3,213.7 ch/s`** (`0.311 ms/ch`, `4.290×` @ 8T); End `3,280.3` (1T) -> **`12,295.6 ch/s`** (`0.081 ms/ch`, `3.748×` @ 8T).
- **Binary size:** `mchyper-worldgen` release binary = **1,312,392 bytes (1.25 MiB)** Linux / **1,328,640 bytes (1.27 MiB)** Windows (vs 49.24 MiB `server.jar` + OpenJDK 25 — **39.4× smaller JAR alone**).
- **Honest scope differences**: Stock Mojang `1.21.1/server.jar` bootstraps the full Java dedicated server (JVM + datapack/registry initialization, full Mojang `DensityFunction` router, full Jigsaw structure pools, entity/mob spawning, fluid/block scheduled ticks, and writes an extra ~12-chunk partial proto-chunk halo around forced full chunks). `mchyper-worldgen` is a standalone pure-Blood native generator (SIMD `f64x4` 3D terrain/caves/aquifers, all 53 Overworld + 5 Nether + 5 End biomes, 7+3 ores, 10+ deterministic multi-chunk structures incl. Nether Fortresses, Bastion Remnants, Ocean Monuments & Ancient Cities with `LootTable` chests & `SpawnData` spawners, SkyLight/BlockLight + deterministic `PoolTasks` cross-chunk border relight, heightmaps, Zlib `.mca` + `level.dat`, with zero JVM, zero entity spawning, and no Jigsaw pools).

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
