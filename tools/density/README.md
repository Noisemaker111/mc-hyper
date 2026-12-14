# Density-function scorecard (Stage 4.2a)

One command times vanilla 1.21.1's overworld terrain noise per chunk, single-threaded
on one pinned core, with a checksum any faster evaluator must match bit for bit:

```
bun tools/density/run.ts            # 1,024 chunks (0..31 x 0..31), seed 12345, 5 timed repeats after 3 warm-ups
bun tools/density/run.ts --nodes    # density-function node types/counts in the overworld router
bun tools/density/run.ts --compiled # stock fill, plus the compiled-router evaluator vs stock compute() (below)
bun tools/density/run.ts --profile  # async-profiler itimer over the run -> .runs/density/profile.collapsed (see PROFILE.md)
bun tools/density/run.ts --no-wait  # skip the box lease / quiet-box gate (stacks deliberately)
```

`run.ts` compiles `DensityBench.java` against a Mojang-named
`server-1.21.1-…-srg.jar` and its `libraries/`: pass `--jar` (or
`MCHYPER_DENSITY_JAR` / `MCHYPER_DENSITY_LIBS`) on a bare sandbox, else the installed
ATM10 tree, else it fetches and installs NeoForge 21.1.268 into the shared cache.
JDK 21 comes from `ensureJdk` in `tools/lib/fetch.ts` when present. No systemd or
server is needed. Pinned core: `MCHYPER_DENSITY_CORE`. By default it takes the box
lease and runs the JVM under `taskset` when available.

The Java harness bootstraps vanilla offline (no server, no world), builds the overworld
`RandomState`/`NoiseRouter`, and fills fresh `ProtoChunk`s with
`NoiseBasedChunkGenerator`'s stock fill (`doFill`, the method `fillFromNoise` runs on a
background executor — invoked here on the calling thread so the timing is one core).
It reports median ns/chunk and spread over the repeats (fill only; checksums are computed
outside the timed section), with `/proc/loadavg` recorded on every timing line, and a
checksum over every filled block state plus
`finalDensity` sampled on the noise-cell grid. `--nodes` walks the router with a
`DensityFunction.Visitor` and prints per-field and per-type node counts.

## The compiled evaluator (`--compiled`, Stage 4.2c prototype)

`CompiledRouter.java` reads the graph `NoiseChunk` evaluates for a point (router
graph with Holders resolved and Markers transparent — their `compute` delegates)
and emits one ASM-generated class per graph: straight-line segment methods over
a `double[]` temp array, shared node objects computed once, stock's exact
operation order throughout (including `dcmpl`/`dcmpg` NaN and signed-zero edges
in min/max/range-choice, and float-for-float Hermite math in splines). Nodes are
recognised by record-component shape and then *proved* by probing their own
`compute` against candidate stock formulas bit-for-bit over a 581-context
stream (a candidate is accepted only when uniquely viable with discriminating
contexts, or when all viable candidates provably agree over the children's
stock bounds); anything unproved — `BlendedNoise`, blends, mod-added types —
is called through its own `compute`. Range pruning (range-choice sides,
min/max dominance, clamp saturation) uses outward-rounded bounds
(`nextDown`/`nextUp` of stock bounds intersected with rule bounds) and fires
only on a proof; the vanilla graph has no provable instances under stock
bounds (pruned=0 there), and a synthetic-graph check in the harness proves all
three prune kinds fire and stay bit-identical where bounds do prove them.
`--compiled` verifies the evaluator bit-identical to stock `compute` on the
checksum grid (so the density checksum matches) plus 20,000 pseudo-random
points, then times stock vs compiled `compute` interleaved over the same
1,225 cell-corner points per chunk. It does not replace `doFill`'s
interpolation/cache machinery — see PROFILE.md for what that leaves on the
table. The generated class is single-threaded (one instance per thread).
