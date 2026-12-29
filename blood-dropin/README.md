# `blood-dropin`: the engine inside the drop-in

Blood kernels that a real Java Minecraft calls through [`agent/`](../agent/README.md). Shared version-neutral kernels (entity spatial queries, tracking sweeps, section bitplane collision, deflate/zlib compression, biome Voronoi zoom, and SIMD climate search) live in [`blood-engine/`](../blood-engine/) (`mc_engine`) and are consumed by BOTH `blood-server` (`mc_tick`, `mc_world`) and `blood-dropin`. Contract: [docs/bridge.md](../docs/bridge.md).

| File | What it does |
| --- | --- |
| `noise.blood` | `PerlinNoise` octaves at many points, four at a time; used by `terrain.blood` |
| `terrain.blood` | every block of a chunk's terrain: density functions, cell interpolation, aquifers and ore veins ([tables](../docs/bridge.md#terrain-tables)) |
| `sweep.blood` | which tracked entities one moving player starts or stops seeing, by the game's whole rule; the sweep through the game's `ChunkMap.move` is 8.6x with 20 players among 1,500 entities (`bun agent/build.ts families ... TrackingFamily`) |
| `tracking.blood` | which entities are in a player's tracking range; through the game's `ChunkMap.move` the whole patch is 1.5x, but the default pass 2 rarely calls this (`bun agent/build.ts families ... TrackingFamily`) |
| `climate.blood` | the biome search (`Climate.RTree.search`) over a flat copy of the tree, two SIMD box distances per node |
| `lighting.blood` | the increase half of light propagation (`LightEngine.propagateIncreases`, block and sky) over a box of sections |
| `collision.blood` | which blocks near a moving box can matter, from bit maps of the game's sections; also what a creature has around it: which blocks are not air, hold a fluid, do something to a body inside, or worry a path |
| `near.blood` | which entities touch a box, in the game's order |
| `visible.blood` | which entities are surely off screen: every box against the camera's six planes, once a frame, on the boxes of `near.blood` (`bun agent/build.ts client ... VisibilityFamily`) |
| `path.blood` | a walking creature's whole path search: block types, floors, jumps, nodes, heap and targets, with the game's float arithmetic; it pauses where only the game can judge a shape and goes on from there. 2.27x through the game's `PathFinder` (`bun agent/build.ts families ... PathFamily`) |
| `pack.blood` | a chunk section made ready to be saved: blocks numbered as they come, numbers packed; 2.48x through the game's `PalettedContainer.pack` (`bun agent/build.ts families ... PackFamily`) |
| `movement.blood` | an entity's whole step against whole blocks, stepping up included, and the block it stands on; 3.8x through the game's `Entity.collide` (`bun agent/build.ts families ... MovementFamily`) |
| `minds.blood` | which of a creature's behaviours could start now, from the memories it holds as bits; 2.1x through the game's `Brain.tick` for villagers (`bun agent/build.ts families ... BrainFamily`) |
| `ticks.blood` | a level's chunk tick: which chunks tick, where creatures could spawn, and which blocks get a random tick, drawing the game's own random numbers; it stops wherever the game or a mod must act. 1.39x through the game's `ServerChunkCache.tickChunks` (`bun agent/build.ts families ... TickFamily`) |
| `surface.blood` | which block each stone of new land turns into: the world's rules as a flat list of questions, walked down each column, one answer for as many blocks as it holds for; it stops where only the game or a mod can answer. 6x to 19x through the game's `NoiseBasedChunkGenerator.buildSurface` (`bun agent/build.ts families ... SurfaceFamily`) |
| `pages.blood` | finds Java's heap and compiled code in the process's memory map and asks Linux for 2 MB pages there; the only file here that calls the system (`madvise`) |
| `compression.blood` | deflate and inflate on whole buffers |
| `jni.blood` | the functions Java sees |

```sh
cd blood-dropin && blood check dropin_tests.blood && blood test   # check first: blood test 0.0.19 hangs on a type error
bun agent/build.ts bench LIBRARIES REGION                         # against the real game's classes and a saved .mca
```

## Windows library

`bun agent/build.ts` on Linux also cross-builds `mchyper.dll` (`blood build dropin --emit cdylib --target x86_64-pc-windows-msvc`). Blood 0.0.19 compiles and links it with `lld-link`, but the import libraries are Microsoft's: the build fetches them once a machine (a minute, 10 MB kept in `~/.mmt/mc-hyper/windows-libs`). The DLL needs `VCRUNTIME140.dll`, which the JDK ships. The unit tests pass with it on Windows Temurin 21 under Wine (36 of 36); it has not run on real Windows.

NBT parsing and writing have no kernel here: the game's tags must stay Java objects, so that family is Java glue ([agent/README.md](../agent/README.md#replaced-families)).

Ore veins and event dispatch have no kernel here ([why](../agent/README.md#replaced-families)).

A batch of 5 noise points is slower in Blood than in Java (0.85x); from about 49 it is faster. Call it only with batches.
