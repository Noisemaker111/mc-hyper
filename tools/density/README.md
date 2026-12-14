# Density-function scorecard (Stage 4.2a)

One command times vanilla 1.21.1's overworld terrain noise per chunk, single-threaded
on one pinned core, with a checksum any faster evaluator must match bit for bit:

```
bun tools/density/run.ts            # 1,024 chunks (0..31 x 0..31), seed 12345, 5 timed repeats after 3 warm-ups
bun tools/density/run.ts --nodes    # density-function node types/counts in the overworld router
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
