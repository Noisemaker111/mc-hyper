# Faster terrain noise (Stage 4.2)

> **Frozen reference (legacy stack).** Terrain-noise plan for the stopped Rust/Java stack. Current worldgen is [blood-worldgen](../blood-worldgen/README.md).

Why: noise and density functions are 29% of ATM10's generation CPU (PERF.md "Terrain generation"), the largest piece of real game work, and ATM10's overworld router is vanilla 1.21.1's unchanged. Calcite spends 3.8× less CPU per chunk than vanilla on the same test; its worldgen compiles the router into a small program and uses value ranges to skip work (ideas only: Jon, 2026-12-13, no Calcite code).

## What the stock code does

A chunk's noise fill walks a tree of `DensityFunction` objects (the noise router: final density, aquifer and ore-vein inputs) at the corners of 4 × 8 × 4 cells and interpolates inside each cell. Most nodes are tiny (add, mul, clamp, min, max, abs, squeeze, spline, range choice); the leaves sample Perlin octave noise. Each evaluation is an interface call per node, so the JIT sees megamorphic `compute` calls it cannot inline, and every node is evaluated even when its value cannot change the result (a `max(a, b)` where `a`'s lowest value is above `b`'s highest, a `range_choice` whose input range sits wholly on one side).

## Plan, each step measured with the scorecard (ns/chunk + checksum; its runner lands with step 1 under tools/density)

1. Scorecard (4.2a, in progress): stock ns/chunk single-threaded for the 1,024 chunks of the chunk test, a checksum of every block state and density, and the node-type table.
2. Ranges (4.2b): every node already reports `minValue()`/`maxValue()`. Use them to prove, once per router, which children can never affect a parent (min/max dominance, clamp saturation, range-choice sides). Only a proof made with outward-rounded bounds counts; anything unproved is evaluated as stock. Output: the same checksum, fewer node evaluations; count them.
3. Compiled router (4.2c): generate one JVM class per router at runtime (ASM, as the agent already does for tracking accessors) that evaluates the pruned tree as straight-line code over cached fields: the same double operations in the same order as stock, so results are bit-identical, and no interface calls for the JIT to give up on. Nodes the compiler does not know (mod-added types) are called through their own `compute`, so any pack works. The compiler reads the router the server actually built, after TerraBlender, Lithostitched and the rest have wrapped it, never a router read from the datapack. Mixins reach this code too: in ATM10, 5 mods patch `NoiseChunk` (YUNG's API, Iron's Spellbooks, Lithostitched, ModernFix, The Bumblezone), 6 patch `NoiseBasedChunkGenerator`, 3 patch `SurfaceSystem` (census of 2,368 server mixin classes, 2026-12-14). So the compiled path takes over only the methods whose post-mixin bytecode still has the stock shape, checked per method at class load, and calls the patched method otherwise.
   Built (2026-12-14, `tools/density/CompiledFill.java`): the compiled router runs inside the stock fill with the identical block checksum over the scorecard's 1,024 chunks. See "The compiled fill" below.
4. Batched noise (4.2d, only if 3 leaves Perlin sampling on top): evaluate a cell's corner column in one call (`fillArray` already hands out arrays) with 4-wide AVX2 doubles in Java's exact operation order (no FMA), native through the existing bridge; bit-exact against the scalar path for every sample.

## The compiled fill (4.2c, built)

The point evaluator's 2.4× (PERF.md) was measured with every cache marker transparent. Inside a real `NoiseChunk` stock is better than that: `flat_cache`, `cache_2d` and `cache_once` already memoise, the interpolators evaluate the expensive subtrees only at cell corners, and `compute` skips what it does not need (a `range_choice` side, a multiplication by zero, the far arm of a `min`/`max`, the spline intervals a coordinate is not in). An eager compiled graph dropped into that loses most of its lead. So the fill compiler is a different one, built around what `NoiseChunk` does.

Nothing in `NoiseChunk`, `Aquifer` or the generator is patched. The only change is the router a `RandomState` hands out: each of its fields becomes a template. `NoiseChunk`'s constructor maps the router through its own visitor, as it always has, and the template answers with a small graph for that chunk: stock marker records, so `NoiseChunk` still builds and drives its own interpolators and flat caches, each wrapping one generated class (a segment) for the part of the graph between markers.

```
router field -> top segment -> interpolated(column segment)   NoiseChunk fills cell corners through it
                            -> flat_cache(flat segment)       NoiseChunk fills its 5x5 grid through it
                            -> unknown node                   its own mapAll and compute
```

A segment evaluates in stock's exact operation order, lazily: a branch stock does not take is not evaluated, a node used twice is computed once per point, and a subgraph proven to depend on x and z only is computed once per column (what `cache_2d` does for the nodes a datapack marked, extended to every node the proof covers). Splines run as a small interpreter over extracted float tables with stock's binary search and float arithmetic. Nodes of unknown type are called through their own `compute`.

The cell fast path is where the fill's time went. Stock evaluates the graph above the interpolators 128 times per 4 × 8 × 4 cell, and each interpolator does a full trilinear `lerp3` (7 lerps) per block. `lerp3` interpolates x first, then y, then z, and the x and y steps do not depend on z, so the top segment tabulates them per cell from the corner columns its column segments just filled: the same operations on the same operands, 208 lerps per interpolator per cell instead of 896. It reads the corners from the interpolators' own slice arrays and checks its reading against the stock interpolator at one interior block of every cell; on any doubt that cell is evaluated through stock's per-block calls. The scorecard run takes the fast path for every cell (`cells_slow=0`).

It fails closed at four levels, each counted in the scorecard's `compiled_fill_stats` line:

- A node the classifier cannot prove bit for bit against its own `compute` is called through (vanilla: the old blended 3D noise).
- A router field is left to stock when a marker in it is not observably pure where stock evaluates it: `cache_2d` over a function not proven x/z-only, `cache_once` above the interpolators (its stock result depends on call order), nested interpolators, a marker of unknown behaviour.
- A `NoiseChunk` gets the stock mapping when it blends old terrain (a leaf the compiler folded as a constant is replaced by that chunk's visitor), and so does any visitor that is not a `NoiseChunk`'s. A walk by such a visitor before the first chunk does not disable anything: calibration waits for a visitor that wraps markers.
- A cell falls back to stock's per-block evaluation when the corner check disagrees or the fill order is not the one verified.

Markers are recognised by what they do, never by name. On the first `NoiseChunk`, each constant of the marker enum is wrapped around a probe function and classified from the wrapper's behaviour: calls at y = 0 during wrapping (flat cache), a second call at the same x and z answered without calling (2D cache), an array handed to the wrapped function (interpolator), a second array fill answered by copying (once cache), a fill handed to the context provider (cell cache).

What it leaves, from the profile of the compiled fill (`tools/density/PROFILE.md`): the aquifer is now 38% of the fill, the Perlin leaves under the interpolators 18%, the compiled cell kernel 15%, the stock per-block interpolator updates 11%. With the compiled aquifer (below), the aquifer is 14% and the fill is bound by `fillSlice` (25%), `selectCellYZ` (20%) and the per-block interpolator updates (17%).

### Running it

`bun tools/density/run.ts --compiled` runs the full fill twice per repeat, stock then compiled, in one JVM: the same `doFill` on a second `RandomState` (same seed) whose router `CompiledFill.install` replaced. Every repeat's block hash must equal stock's or the run throws. It adds these lines to the scorecard output (the `repeat N:` and `median_ns_per_chunk=` lines stay stock's):

```
fill_repeat N: compiled=<ns/chunk> stock=<ns/chunk> speedup=<x> blocks=<hash> match=true
fill_median compiled=… spread_compiled=[…] stock=… spread_stock=[…] speedup=…
fill_repeats_ns_per_chunk compiled=…
fill_foreign_walk stock_nodes=… compiled_first=… compiled_again=…
fill_consumers heights=… columns=… climate=… substance=… match=true
fill_blended chunks=9 blocks=<hash> stock_sessions=9 compiled_sessions=0 match=true
fill_checksum mode=ab blocks=<hash> all_repeats_match=true
compiled_fill_stats disabled=no … sessions=… stock_sessions=0 … cells_fast=… cells_slow=0
```

`compiled_fill_stats` is the proof the compiled path ran: `sessions` NoiseChunks bound compiled segments, `cells_fast` cells took the compiled cell kernel, `cells_slow` fell back to stock per-block calls (reasons after `slow_why:`), `stock_fields` lists router fields left to stock. The run throws when `sessions` or `cells_fast` is 0, so a silent fallback cannot pass as a match. Three more checks run on the way, each throwing on a difference. `fill_consumers` compares the other users of a `NoiseChunk` built from the transformed router with stock: `getBaseHeight` and `getBaseColumn` (structure placement, a one-cell `NoiseChunk` per call, 768 columns up to 30,000 blocks out), the cached climate sampler (biomes), and the aquifer asked at single points (carvers). `fill_foreign_walk` walks the compiled router with a visitor that is not a `NoiseChunk`'s before any chunk exists: it must get the stock graph, and compilation must still start on the first real `NoiseChunk`. `fill_blended` fills 9 chunks with a `Blender` that is not the empty one (it holds no old chunks, so the blocks must equal the plain fill's) and requires every one of them to have been mapped stock.

With `--dump`, a `--compiled` run writes the compiled fill of the first repeat, so `--compiled --dump b.dump --compare <stock.dump>` diffs compiled against a dump from a run without `--compiled`.

System properties, passed through `JAVA_TOOL_OPTIONS` (the README's `--compiled` paragraph predates this and describes only the point evaluator, which still runs afterwards):

- `-Dmchyper.fill=ab|compiled|stock`, default `ab`. `compiled` runs only the compiled fill, so its JIT never sees the stock side; compare it with a plain run (no `--compiled`) in the same job. One JVM running both sides shares type profiles in `NoiseChunk` and the aquifer, which can flatter or hurt either side, so time it both ways.
- `-Dmchyper.fill.nopoints=true` skips the point-evaluator section.
- `-Dmchyper.fill.debug=true` prints the stack when compilation disables itself.

### For the agent stage

The transform has to be installed on the router the server ends up with (after mods wrapped it), before the first `NoiseChunk`; a visitor class that is not a `NoiseChunk`'s meets one extra marker on its first walk (how its kind is learnt; later walks are stock node for node), which binding at `NoiseChunk` construction would remove; and the harness still names three classes it compiles against (`CubicSpline`, `DensityFunction$NoiseHolder`, the spline's `Point`), which the agent has to find by shape. Record components are matched by type and proved by probing, never by name.

## The aquifer (4.2d, built)

After the compiled fill, the aquifer was 38% of what was left (`Aquifer$NoiseBasedAquifer.computeSubstance`, 25% in its own code). For every block whose density is not positive, stock ranks the 12 aquifer centres around it (2 × 3 × 2 grid cells; each centre drawn once per chunk from the positional random), takes the nearest centre's fluid status, and when the two nearest are about equally close adds a pressure term per pair, which may read the barrier noise and can turn the block solid. Counted over the scorecard square (`-Dmchyper.fill.aquifer.count=true`): of 7.0 M calls, 1.8 M are solid at once and almost all of the rest end as air in the sky. Only 7% go through the pressure terms, and 4,420 read the barrier.

`tools/density/CompiledAquifer.java` makes the same decision with less work, and stays exact:

- The sky shortcut. If a block's y is at least 5 above every fluid level among its 12 candidate centres, every branch of stock's decision ends in air. The nearest status is air at that y. Each pressure term is negative, because the y offset puts the pressure below -2, so stock's own clamp skips the barrier noise, and a non-positive density plus a negative term stays non-positive. So the block is air without the search. Of the 5.2 M non-solid calls, 4.7 M take it. The threshold is kept per grid cell and computed one status at a time, only while the block is still above every level known so far, so a cave block stops at the first status above it.
- The random draws stay stock's. The first block of a cell that reaches the decision draws the cell's missing centres in stock's candidate order. That is the block where stock's search draws them, so the sequence of positional draws is stock's draw for draw.
- The flag stays stock's. `shouldScheduleFluidUpdate` after a sky block depends on the two nearest distances. It is computed when someone asks for it. doFill asks for every block but acts only on blocks that are not air, so in the fill it never has to be computed. A post-processing hash next to the block hash (`postprocess=` on `fill_checksum`) checks the marks doFill made from the flag.
- Everything else (lava, blocks below the threshold, cells at the edge of the chunk's grid) runs stock's decision operation for operation. That keeps stock's candidate order, its ties (`>=`), its index arithmetic (including where it would alias or throw for a point outside the chunk), its NaN-means-unread barrier memo and the same double expressions. Centres live in flat int arrays.
- Fluid statuses are computed by the stock aquifer's own method on the stock instance (surface sampling, floodedness, spread, lava), cached in an array indexed as stock indexes it. The sky threshold computes some statuses stock never needs (1,172 against 736 over four chunks). Most of them are centres high above the surface, where stock's method returns after one lookup.

How it gets in without patching a class. NoiseChunk builds its aquifer in its constructor and reads it through a field: the block filler and doFill both ask the chunk. After the aquifer exists, the constructor maps the compiled finalDensity a second time (`cache_all_in_cell(add(finalDensity, beardifier))`), so the compiled segment's `mapAll` gets the chunk's visitor. The chunk is the visitor's one captured value that is both a `ContextProvider` and a `FunctionContext`. The aquifer is the chunk's one field whose type is an interface with exactly `(FunctionContext, double) → reference` and `() → boolean`. That field is set to the compiled aquifer, built from the stock one's state.

It is replaced only when the stock aquifer's class is the one reimplemented. Its bytecode, with every class, field and method name turned into a token in order of appearance (its own members in declaration order) and debug information dropped, together with the bodies of the static, constructor and final helpers it calls (two levels deep: `BlockPos` packing, `FluidStatus.at`, the `Mth` maps, the deep-dark test, the router accessors), must hash to `CompiledAquifer.EXPECTED`. Names do not enter the hash, so a remapped or renamed copy of the same code matches. Anything else keeps stock: a mixin into the aquifer, a version that changed it, the disabled aquifer (another class) or a NoiseChunk without one aquifer-shaped field. Methods the compiled aquifer only calls (NoiseChunk's surface sampling, the fluid picker, the density functions, the positional random) are not hashed, because it calls them exactly as stock does. The roles of the six density-function fields and five ints come from declaration order, which the hash pins.

Each chunk's outcome is counted on the `compiled_fill_stats` line: `aquifers=` replaced, `aquifer_stock=` kept, with reasons after `aquifer_stock_why:`. The run throws when no chunk got the compiled aquifer. `fill_aquifer_failclosed` shows the stock side working. A generator with aquifers turned off hands each NoiseChunk the disabled aquifer, so all four chunks keep it, with blocks equal to stock's for those settings. And the stock class with the similarity divisor changed from 25.0 to 24.0 (what a mixin would do) hashes to something else and would not be accepted. `-Dmchyper.fill.aquifer=stock` keeps every stock aquifer, for an A/B of this file alone.

For the agent stage: the harness compiles against `Aquifer`, `FluidStatus`, `FluidPicker`, `PositionalRandomFactory`, `RandomSource`, `BlockPos` and `Blocks` by name. The agent has to bind them from the references in the hashed bytecode, which the hash already pins. It also has to read the class bytes after transformation (the harness reads the jar's), and it needs to open NoiseChunk's package to set the field.

## How the agent finds it without names

`DensityFunction` is recognisable by shape on every version since 1.18: an interface with `compute(Context) → double`, `fillArray(double[], ContextProvider)`, `mapAll(Visitor) → Self`, `minValue() → double`, `maxValue() → double`. `mapAll` walks any router generically. Node semantics are recognised by bytecode shape (two children combined with `DADD`, a clamp between two constants, a spline's coordinate and points), the way `TrackShape` proves the tracking update; an unrecognised shape stays a call.

## Parity gate

Bit-identical checksum over the 1,024 chunks of the scorecard, then `chunks.ts` worlds compared region by region (block states, heightmaps, biomes) against stock for the same seed, then the oracle. Any difference disables the patch, as the shadow check does for tracking.
