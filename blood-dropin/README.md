# `blood-dropin`: the engine inside the drop-in

Blood kernels that a real Java Minecraft calls through [`agent/`](../agent/README.md). Contract: [docs/bridge.md](../docs/bridge.md).

| File | What it does |
| --- | --- |
| `noise.blood` | `PerlinNoise` octaves at many points, four at a time. **Not called by the game yet** |
| `tracking.blood` | which entities are in a player's tracking range; through the game's `ChunkMap.move` the whole patch is 1.5x, but the default pass 2 rarely calls this (`bun agent/build.ts families ... TrackingFamily`) |
| `climate.blood` | the biome search (`Climate.RTree.search`) over a flat copy of the tree, two SIMD box distances per node |
| `lighting.blood` | the increase half of light propagation (`LightEngine.propagateIncreases`, block and sky) over a box of sections |
| `compression.blood` | deflate and inflate on whole buffers |
| `jni.blood` | the functions Java sees |

```sh
cd blood-dropin && blood check dropin_tests.blood && blood test   # check first: blood test 0.0.19 hangs on a type error
bun agent/build.ts bench LIBRARIES REGION                         # against the real game's classes and a saved .mca
```

NBT parsing and writing have no kernel here: the game's tags must stay Java objects, so that family is Java glue ([agent/README.md](../agent/README.md#replaced-families)).

Ore veins and event dispatch have no kernel here ([why](../agent/README.md#replaced-families)).

A batch of 5 noise points is slower in Blood than in Java (0.85x); from about 49 it is faster. Call it only with batches.
