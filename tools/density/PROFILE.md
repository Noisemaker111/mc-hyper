# Where stock fill time goes (Stage 4.2c profile)

Two captures: the first (self time by frame) was taken before the compiled fill
existed; the second, at the end, splits the fill by phase for stock and for the
compiled fill.

Method: `bun tools/density/run.ts --profile --no-wait --size 16 --repeats 3 --warmup 2`
(async-profiler itimer, 1 ms, all threads, collapsed stacks; aggregates below are the
bench's main thread, 67,099 samples). The box was busy during the capture (loadavg
6–17 from other projects), so absolute ns/chunk in that run (~49 ms) is not quotable;
the *shares* are the usable output. The quiet-box stock baseline is measured
separately (see PERF.md / the scorecard's own stock repeats).

## Top self time (main thread)

| share | frame |
| --- | --- |
| 12.0% | `net.minecraft.util.Mth.lerp(float,float,float)` |
| 11.2% | `Aquifer$NoiseBasedAquifer.computeSubstance` |
| 5.2% | itable stub (megamorphic interface dispatch) |
| 5.1% | `SimplexNoise.dot` |
| 4.2% | `Mth.lerp2` |
| 4.1% | `NoiseChunk$NoiseInterpolator.compute` |
| 3.0% | `java.util.ArrayList` (forEach/elementAt over interpolator+cache lists) |
| 2.1% | `ImprovedNoise.noise` |
| 1.9% | `Mth.lerp3`, `Mth.floor` |
| 1.7% | `PerlinNoise.getValue` |
| 1.4% | `DensityFunctions$PureTransformer.compute` |
| 1.2% | `DensityFunctions$Ap2.compute` |

By class: Mth 22.5%, Aquifer 14.2%, NoiseInterpolator 6.4%, itable 5.2%,
SimplexNoise 5.1%, ImprovedNoise 4.6%, PerlinNoise 2.4%, NoiseChunk 2.2%, Math 2.1%.

## Reading

Roughly four buckets:

1. **Noise leaves** (ImprovedNoise + PerlinNoise + SimplexNoise + NormalNoise,
   ~12–15% self): the actual Perlin octave sampling. A compiled graph still pays
   this; only batched/offset sampling (a later stage) attacks it.
2. **Interpolation + spline lerps** (~25–30%): `Mth.lerp/lerp2/lerp3` and
   `NoiseInterpolator` — cell interpolation of marked subtrees and the float
   Hermite math inside `CubicSpline$Multipoint.apply`. The compiled point
   evaluator inlines the spline math float-for-float (no `Spline$Point`
   allocation, no virtual `apply` per level) but does not replace cell
   interpolation in `doFill` — that boundary (NoiseChunk's marker wrappers) is
   where a production patch must compile per-marker segments instead.
3. **Aquifer + material rules + block writes** (~20–25% inclusive, outside the
   finalDensity graph): `computeSubstance` alone is 11.2% self. Untouched by
   graph compilation.
4. **Graph traversal/dispatch** (~10–15%): itable stubs, `ArrayList.forEach`
   over NoiseChunk's interpolator/cache lists, `Ap2`/`PureTransformer` frames,
   and re-evaluation of shared subtrees at every occurrence (the point graph
   has 4,312 mapAll occurrences but only 490 distinct node objects; stock
   `compute` re-walks shared objects per occurrence). This is the bucket the
   compiled straight-line evaluator removes, together with the interface-call
   surface the JIT cannot inline.

Inclusive anchors: `doFill` 80.4% of main-thread samples (the rest is scorecard
checksum sampling and start-up), `Ap2.compute` 36.1%, `RangeChoice.compute`
35.3%, `NoiseInterpolator.fillArray` 20.7%, `getInterpolatedState` 23.3%,
`NoiseHolder.getValue` 14.4%.

Correction (2026-12-14): the 12.0% `Mth.lerp` row is the `double` overload (the
interpolators' lerp3 chain), not the float one; the float lerps inside splines
are a small part of it.

## What the point evaluator claims (and does not)

The second half of `--compiled` times stock `finalDensity.compute` vs the
compiled point evaluator (`CompiledRouter`) over the same 1,225 cell-corner
points per chunk, interleaved in one JVM. That is a same-work ratio for bucket 4
with every marker transparent, so it is not the doFill ratio: inside a real
NoiseChunk stock already caches (flat_cache, cache_2d, cache_once) and skips
branches it does not take, and an eager evaluator would lose both.

# The fill by phase, stock and compiled (Stage 4.2c, `CompiledFill`)

Same method (`--profile --no-wait --size 16 --repeats 3 --warmup 2`, 256 chunks,
box load 3–5, so shares only). Shares are inclusive, of `doFill`'s samples
(36,224 for stock). The compiled column is a JVM that ran only the compiled fill
(`JAVA_TOOL_OPTIONS="-Dmchyper.fill=compiled -Dmchyper.fill.nopoints=true"`).
In those two runs stock took 28.5 ms per chunk and compiled 21.6 ms, which the
last two columns use to turn shares into time.

| phase of `doFill` | stock | compiled | stock ms | compiled ms | what it is |
| --- | --- | --- | --- | --- | --- |
| `getInterpolatedState` | 38.4% | 44.9% | 10.9 | 9.7 | per block: aquifer, then ore veins |
| of which `Aquifer.computeSubstance` | 32.6% (20.3% self) | 37.8% (25.4% self) | 9.3 | 8.2 | stock in both |
| `selectCellYZ` | 22.2% | 15.4% | 6.3 | 3.3 | 128 evaluations of the graph above the interpolators per cell |
| `fillSlice` | 20.0% | 17.6% | 5.7 | 3.8 | cell-corner columns under `interpolated` (the Perlin sampling) |
| `updateForY/X/Z` | 6.9% | 10.8% | 2.0 | 2.3 | per-block interpolator lerps (`ArrayList.forEach` over the interpolator list) |
| `setBlockState` | 4.5% | 6.1% | 1.3 | 1.3 | block writes |
| `createNoiseChunk` | 5.0% | not split out | 1.4 | – | flat caches, per-chunk setup |

So the compiled fill halves `selectCellYZ` and takes a third off `fillSlice`;
the phases that are still stock (aquifer, per-block interpolator updates, block
writes) cost what they did and now make up most of the fill. The milliseconds
come from a loaded box and two separate captures: they place the phases, they
are not a speed claim. Across this session's dev-box runs the compiled fill was
1.2–1.5× stock per repeat with identical blocks (1,024 chunks, one JVM,
interleaved: 37.6 and 40.7 ms stock against 32.2 and 27.2 ms compiled; a
compiled-only JVM: 22.3 and 22.1 ms). The quiet-machine A/B is the Lead's.

What is left in the compiled fill, largest first:

1. The aquifer, 38% (25% in `computeSubstance`'s own code: the fluid-level grid,
   the 12-candidate nearest-aquifer search, pressure). It is plain Mojang code
   with per-chunk state, not a density graph; the density functions it calls
   (barrier, floodedness, spread, lava, erosion, depth) already run compiled.
2. `fillSlice`, 18%, now bound by the noise leaves: `ImprovedNoise` 14.5%,
   `BlendedNoise` 6.1% (the old 3D base noise, called through). Only batched or
   vectorised Perlin sampling (4.2d) moves it.
3. `selectCellYZ`, 15%: the compiled cell kernel (11%) plus stock's
   `cache_all_in_cell(add(finalDensity, beardifier))` shell around it.
4. `updateForY/X/Z`, 11%: NoiseChunk walking its interpolator list per block to
   keep the stock interpolators' state current. The compiled cell kernel does not
   read that state, but the aquifer and ore veins read interpolated values
   through it, so it stays.
