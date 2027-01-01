# Terrain-noise experiment

**Paused.** This belongs to the earlier plan of making real Java Minecraft faster, which is on hold. The code is kept, nothing in the server, the client or the drop-in uses it, and nothing here is a claim that it works today. The server's own worlds come from [`blood-overworld`](../../blood-overworld/README.md).

It asks whether vanilla 1.21.1's Overworld terrain noise can be compiled into straight-line Java bytecode and still give the same blocks. `DensityBench.java` starts the game's classes with no server and no world, and fills chunks with the game's own `NoiseBasedChunkGenerator.doFill`. It fills them again through the compiled code and stops if any block differs. The design, and why each step stays exact, is in [docs/density.md](../../docs/density.md).

## Files

- `run.ts`: fetches what is needed, compiles the Java files here and runs them.
- `CompiledRouter.java`: turns the density functions, evaluated at single points, into one class.
- `CompiledFill.java`: compiles them inside the game's real chunk fill.
- `CompiledAquifer.java`: replaces the aquifer, and only when the game's class is exactly the one it was written for.
- `compare.ts`: compares two dumps of filled blocks.
- `summary.ts`: reads the run's printed lines. Its test is `tools/lib/density-summary.test.ts`.

## Running it

```sh
bun tools/density/run.ts --nodes                      # the kinds of density function in the Overworld, and how many
bun tools/density/run.ts --fill ab --size 4           # the game's fill beside the compiled one, which must match
bun tools/density/run.ts --dump a.dump                # write the filled blocks
bun tools/density/run.ts --fill compiled --dump b.dump --compare a.dump
```

Other options: `--seed`, `--size` (chunks along each side), `--aquifer stock` to keep the game's aquifer, `--jar` and `--libs` for your own server files, and `--no-wait` to skip waiting for a quiet machine.

It needs Java 21. Without `--jar` (or `MCHYPER_DENSITY_JAR`) it runs the NeoForge installer pinned in `tools/manifest.toml` once, for a server jar with the game's real names. `MCHYPER_DENSITY_LIBS` is the same as `--libs`. A run that is not `--nodes` or `--dump` adds a row to a `density-<date>.jsonl` file in `results/`. Do not commit that.

## Dump format

Any other program that makes the same noise fill can be compared with the game by writing this format.

- `<file>`: one little-endian `u16` for each block, with no header. Each is a line number, counted from 0, in the names file. A chunk is 98,304 entries.
- `<file>.names.txt`: one block name a line, such as `minecraft:stone`. Two programs may number the names differently, so compare by name, never by number.
- Order: chunks by x and then z, both from 0; in a chunk, sections from the bottom up; in a section y, then z, then x, with x changing fastest.
- Only the block's name is kept, not its properties.

`bun tools/density/compare.ts <a> <b>` takes `--size`, `--min-y` (-64) and `--height` (384). It exits 0 when they are the same, 1 when they differ and 2 when it cannot read them. Dumps are large; keep them out of Git.
