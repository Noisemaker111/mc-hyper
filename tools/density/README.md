# Density-function scorecard (Stage 4.2a)

One command times vanilla 1.21.1's overworld terrain noise per chunk, single-threaded
on one pinned core, with a checksum any faster evaluator must match bit for bit:

```
bun tools/density/run.ts            # 1,024 chunks (0..31 x 0..31), seed 12345, 5 timed repeats after 3 warm-ups
bun tools/density/run.ts --nodes    # density-function node types/counts in the overworld router
bun tools/density/run.ts --compiled # stock fill, plus the compiled-router evaluator vs stock compute() (below)
bun tools/density/run.ts --profile  # async-profiler itimer over the run -> .runs/density/profile.collapsed (see PROFILE.md)
bun tools/density/run.ts --no-wait  # skip the box lease / quiet-box gate (stacks deliberately)
bun tools/density/run.ts --dump .runs/density/java.dump --compare <other.dump>   # write the fill, then diff it
```

## Dump format (`--dump <file>`)

The first timed repeat's noise fill, written untimed after the repeats (its block hash
is the one the repeats verified). Two files:

- `<file>`: one little-endian `u16` per block position — index into the name table.
  No header. 98,304 entries per chunk at the overworld height (384) — 201 MB for the
  full 1,024-chunk square, so keep dumps in scratch (`.runs/`), never in git.
- `<file>.names.txt` (beside it): one block registry name per line (`minecraft:stone`,
  …); line N (0-based) is index N. Indices are assigned in order of first appearance in
  the traversal, so two writers may assign different indices to the same name —
  compare through each side's own table, never by raw index.

Traversal order (position of entry *i*): chunks x-major then z (`cx*size+cz`, world
x/z from 0), sections bottom-to-top (`minY` first), then within a section y, z, x
(x innermost) — the same order the checksum walks. Block-state properties are not
encoded; the block name is the comparable unit.

`tools/density/compare.ts` diffs two dumps by name: total mismatches, per-chunk counts
for chunks with any, and the first mismatch with world coordinates and both names.
Exit 0 identical / 1 mismatches / 2 usage or format error. It assumes overworld
`minY=-64, height=384` unless `--min-y`/`--height` say otherwise, and derives `--size`
from the entry count when not given. Any other engine producing the same noise fill in
this format and order can be diffed against the Java dump directly.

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

## The compiled aquifer (`CompiledAquifer.java`, Stage 4.2d)

Under `--fill compiled|ab`, each NoiseChunk on the compiled side also has its aquifer
replaced, when the stock aquifer's class has the exact shape reimplemented (a name-free
bytecode hash). Blocks and fluid-update marks (`postprocess=` on `fill_checksum`) must equal
stock's. `compiled_fill_stats` counts `aquifers=` / `aquifer_stock=` with reasons, and
`fill_aquifer_failclosed` shows the cases that must stay stock. `--aquifer stock` keeps
stock's aquifer (an A/B of this file alone), and `-Dmchyper.fill.aquifer.count=true` (via
`JAVA_TOOL_OPTIONS`) prints which path each block took. Design: docs/density.md, "The aquifer".
