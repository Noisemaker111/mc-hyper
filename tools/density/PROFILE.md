# Where stock fill time goes (Stage 4.2c profile)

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

## What `--compiled` therefore claims (and does not)

`--compiled` times stock `finalDensity.compute` vs the compiled evaluator over
the same 1,225 cell-corner points per chunk, interleaved in one JVM — a
same-work ratio for bucket 4 (plus the spline part of bucket 2). It does not
claim the doFill-level ratio: integrating compiled segments behind NoiseChunk's
marker/interpolation boundaries is the agent stage, and buckets 1–3 remain.
