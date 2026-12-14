# Density-function scorecard (Stage 4.2a)

One command times vanilla 1.21.1's overworld terrain noise per chunk, single-threaded
on one pinned core, with a checksum any faster evaluator must match bit for bit:

```
bun tools/density/run.ts            # 1,024 chunks (0..31 x 0..31), seed 12345, 5 timed repeats after 3 warm-ups
bun tools/density/run.ts --nodes    # density-function node types/counts in the overworld router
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
