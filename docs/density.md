# Faster terrain noise (Stage 4.2)

Why: noise and density functions are 29% of ATM10's generation CPU (PERF.md "Terrain generation"), the largest piece of real game work, and ATM10's overworld router is vanilla 1.21.1's unchanged. Calcite spends 3.8× less CPU per chunk than vanilla on the same test; its worldgen compiles the router into a small program and uses value ranges to skip work (ideas only: Jon, 2026-12-13, no Calcite code).

## What the stock code does

A chunk's noise fill walks a tree of `DensityFunction` objects (the noise router: final density, aquifer and ore-vein inputs) at the corners of 4 × 8 × 4 cells and interpolates inside each cell. Most nodes are tiny (add, mul, clamp, min, max, abs, squeeze, spline, range choice); the leaves sample Perlin octave noise. Each evaluation is an interface call per node, so the JIT sees megamorphic `compute` calls it cannot inline, and every node is evaluated even when its value cannot change the result (a `max(a, b)` where `a`'s lowest value is above `b`'s highest, a `range_choice` whose input range sits wholly on one side).

## Plan, each step measured with the scorecard (ns/chunk + checksum; its runner lands with step 1 under tools/density)

1. Scorecard (4.2a, in progress): stock ns/chunk single-threaded for the 1,024 chunks of the chunk test, a checksum of every block state and density, and the node-type table.
2. Ranges (4.2b): every node already reports `minValue()`/`maxValue()`. Use them to prove, once per router, which children can never affect a parent (min/max dominance, clamp saturation, range-choice sides). Only a proof made with outward-rounded bounds counts; anything unproved is evaluated as stock. Output: the same checksum, fewer node evaluations; count them.
3. Compiled router (4.2c): generate one JVM class per router at runtime (ASM, as the agent already does for tracking accessors) that evaluates the pruned tree as straight-line code over cached fields: the same double operations in the same order as stock, so results are bit-identical, and no interface calls for the JIT to give up on. Nodes the compiler does not know (mod-added types) are called through their own `compute`, so any pack works. The compiler reads the router the server actually built, after TerraBlender, Lithostitched and the rest have wrapped it, never a router read from the datapack. Mixins reach this code too: in ATM10, 5 mods patch `NoiseChunk` (YUNG's API, Iron's Spellbooks, Lithostitched, ModernFix, The Bumblezone), 6 patch `NoiseBasedChunkGenerator`, 3 patch `SurfaceSystem` (census of 2,368 server mixin classes, 2026-12-14). So the compiled path takes over only the methods whose post-mixin bytecode still has the stock shape, checked per method at class load, and calls the patched method otherwise.
4. Batched noise (4.2d, only if 3 leaves Perlin sampling on top): evaluate a cell's corner column in one call (`fillArray` already hands out arrays) with 4-wide AVX2 doubles in Java's exact operation order (no FMA), native through the existing bridge; bit-exact against the scalar path for every sample.

## How the agent finds it without names

`DensityFunction` is recognisable by shape on every version since 1.18: an interface with `compute(Context) → double`, `fillArray(double[], ContextProvider)`, `mapAll(Visitor) → Self`, `minValue() → double`, `maxValue() → double`. `mapAll` walks any router generically. Node semantics are recognised by bytecode shape (two children combined with `DADD`, a clamp between two constants, a spline's coordinate and points), the way `TrackShape` proves the tracking update; an unrecognised shape stays a call.

## Parity gate

Bit-identical checksum over the 1,024 chunks of the scorecard, then `chunks.ts` worlds compared region by region (block states, heightmaps, biomes) against stock for the same seed, then the oracle. Any difference disables the patch, as the shadow check does for tracking.
