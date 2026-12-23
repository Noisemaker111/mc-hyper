# `blood-worldgen`

100% pure-Blood (`v0.0.19`, zero C FFI, zero JVM) SIMD Minecraft 1.21.1 Overworld terrain, biome, and Anvil `.mca` world generator.

## Modules

- [`rng.blood`](rng.blood): Bit-exact Minecraft 1.21.1 RFC 1321 MD5 (`RandomSupport.seedFromHashOf`), `Xoroshiro128++` (`XoroshiroRandomSource` + `XoroshiroPositionalFactory`), `Mth.getSeed`, and 48-bit `LegacyRandomSource` (`WorldgenRandom` decoration/feature seeds) — verified bit-for-bit against HotSpot JDK 25.
- [`noise_router.blood`](noise_router.blood): Bit-exact `ImprovedNoise` (16-entry gradient table, quintic fade, Fisher-Yates permutation), multi-octave `PerlinNoise`, `NormalNoise` (Double Perlin), 4-lane `std.simd.f64x4` vertical noise evaluation (`noise_4y_simd`), and SIMD `4×4×4` chunk noise cell trilinear interpolation (`interpolate_cell_4x4x4_simd`).
- [`biomes.blood`](biomes.blood): 6-parameter Overworld climate (`temperature`, `humidity`, `continentalness`, `erosion`, `depth`, `weirdness` + `peaks_and_valleys`), terrain elevation/factor/jaggedness splines, and 15 authentic 1.21.1 Overworld biomes (`plains`, `forest`, `birch_forest`, `taiga`, `snowy_plains`, `desert`, `savanna`, `jungle`, `ocean`, `deep_ocean`, `river`, `windswept_hills`, `stony_peaks`, `badlands`, `swamp`).
- [`terrain.blood`](terrain.blood): Full `16×384×16` (`y = -64..319`, sea level `y = 63`) 3D terrain with cheese & spaghetti caves, ocean/river/perched waterfill, deep lava aquifers (`y <= -54`), bedrock floor gradient, deepslate transition (`y < 0` + `0..7` ramp), biome surface rules, all 7 Overworld ore veins (stone + deepslate variants), and oak/birch/spruce/jungle/acacia trees. Zero hot-loop heap allocations enforced by `@budget(max_heap_allocs: 0)`.
- [`anvil_out.blood`](anvil_out.blood): `blood-server` / `blood-anvil`-compatible `PalettedSection` packing (`SingleValue` / `Indirect` 4..8-bit non-spanning longs / `Direct`), direct zero-DOM 1.21.1 binary NBT writer (`DataVersion = 3955`, 24 sections, `WORLD_SURFACE`/`MOTION_BLOCKING`/`OCEAN_FLOOR` heightmaps), parallel `PoolTasks` multi-region Zlib `.mca` + GZip `level.dat` writer, and verifier.
- [`main.blood`](main.blood): CLI (`bench`, `gen-world`, `verify`).
- [`worldgen_tests.blood`](worldgen_tests.blood): Scrubbed release test suite (`BLOOD_RT_SCRUB=1 blood test --release`).

## Usage (Linux `dev-box`, Blood `0.0.19`)

```sh
cd blood-worldgen
blood check --all-errors
blood lint rng.blood noise_router.blood biomes.blood terrain.blood anvil_out.blood main.blood worldgen_tests.blood
BLOOD_RT_SCRUB=1 blood test --release
blood build -o mchyper-worldgen

# Single-thread & PoolTasks multi-core benchmark
./mchyper-worldgen bench --seed 123456789 --chunks 1024

# Generate a 33x33 (1,089 chunks, 4 .mca regions) world + level.dat and verify
./mchyper-worldgen gen-world --seed 123456789 --radius 16 --out /tmp/test-world --verify
```

## Measured Performance (`dev-box`, 8 cores, Blood `0.0.19`)

| Workload | Threads | Throughput | Latency / Chunk | Hot Allocs | Peak RSS |
|---|---:|---:|---:|---:|---:|
| Chunk gen (`1,024` chunks, `16×384×16`) | 1 | **717.7 chunks/s** | **1.393 ms** | 0 | 4.43 MB |
| Chunk gen (`PoolTasks`, `1,024` chunks) | 8 | **3,067.1 chunks/s** | **0.326 ms** | 0 | 4.43 MB |
| End-to-end `gen-world` (gen + NBT + Zlib `.mca` + disk, `1,089` chunks / 4 regions) | 8 | **1,683.8 chunks/s** | **0.594 ms** | — | 11.0 MB |

- Release binary size: **797,424 bytes (778.7 KiB)**.
- `blood-anvil` cross-decode on generated 4-region / 1,089-chunk world (26,136 sections, 35,911,565 non-air blocks): **0 errors** across both `decode_chunk_1_21_1` (DOM) and `decode_chunk_1_21_1_bytes` (streaming).

## Phase 2 Roadmap (Vanilla Structures & Features)

- Multi-chunk structures: villages, strongholds, mineshafts, ruined portals, ancient cities, woodland mansions, ocean monuments, trail ruins, trial chambers.
- Underground biomes (`dripstone_caves`, `lush_caves`, `deep_dark`), amethyst geodes, lava/water springs, and cross-chunk giant tree / dark-oak canopies.
- Full 1.21.1 `OverworldBiomeBuilder` 53-biome sub-variants (beaches, snowy taiga, cherry grove, meadow, mangrove swamp, lukewarm/warm/frozen ocean variants) and exact piecewise cubic density spline tables.
- Sky/block light propagation (`SkyLight` / `BlockLight` nibble arrays) and initial passive mob spawning in `entities/*.mca`.
