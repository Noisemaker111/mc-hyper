# Compiling terrain noise

**Paused.** This belongs to the earlier plan of making real Java Minecraft faster, which is on hold. Nothing in the server, the client or the drop-in uses it. The server's own worlds come from [`blood-overworld`](../blood-overworld/README.md). How to run it is in [`tools/density`](../tools/density/README.md).

The experiment turns vanilla 1.21.1's Overworld density functions into straight-line Java bytecode and checks that a chunk's blocks come out the same.

## What the game does

A chunk's noise fill walks a tree of `DensityFunction` objects at the corners of cells of 4 × 8 × 4 blocks and interpolates inside each cell. Most nodes are tiny (add, multiply, clamp, minimum, spline), and the leaves sample Perlin noise. Each node is an interface call, which Java's compiler cannot see through.

## The compiled fill

`CompiledFill.java` patches nothing in `NoiseChunk`, the aquifer or the generator. Only the router that a `RandomState` hands out changes: each of its fields becomes a template. `NoiseChunk` maps the router through its own visitor as always, and the template answers with a small graph for that chunk:

```
router field -> top segment -> interpolated(column segment)   NoiseChunk fills cell corners through it
                            -> flat_cache(flat segment)       NoiseChunk fills its grid of columns through it
                            -> unknown node                   its own mapAll and compute
```

A segment is one generated class. It computes in the game's exact order, and only what the game would compute: a branch not taken is not evaluated. A part proven to depend on x and z alone is computed once for each column. Inside a cell the x and y steps of the interpolation do not depend on z, so they are done once and shared.

It falls back to the game's own code at four levels:

- A node that cannot be proven bit for bit against its own `compute` is called as it is.
- A router field stays the game's when a cache marker in it could be observed to behave differently.
- A chunk that blends old terrain, or a visitor that is not a `NoiseChunk`'s, gets the game's graph.
- A cell whose corners do not agree with the game's interpolator, or that is visited in another order, is evaluated block by block.

Markers are recognised by what they do when wrapped around a test function, never by name.

## The compiled aquifer

For each block that is not solid, the game ranks the twelve aquifer centres around it, takes the nearest one's fluid, and may add a pressure between two. `CompiledAquifer.java` makes the same decision with less work:

- **The sky.** A block at least 5 above every fluid level among its twelve centres is air whatever else is computed, so the search is skipped.
- **Random numbers** for a cell's centres are drawn at the block where the game would draw them, in the game's order.
- **Whether a fluid needs an update** is worked out only when somebody asks.
- **Everything else** repeats the game's steps, including ties. Fluid levels are computed by the game's own method.

It replaces the aquifer only when the game's class is exactly the one it was written from: its bytecode, with names taken out, has to hash to `CompiledAquifer.EXPECTED`. A mixin into the aquifer or another version keeps the game's.

## Checks

`run.ts --fill ab` fills the same chunks both ways and stops when any block differs. The run also fails when the compiled code never ran, so falling back cannot pass as a match. Beside the fill it compares the other users of a router: heights for structures, the climate sampler, and the aquifer asked at single points, as carvers do.

These switches go through `JAVA_TOOL_OPTIONS`: `-Dmchyper.fill.aquifer=stock` keeps the game's aquifer, and `-Dmchyper.fill.debug=true` prints why the compiled code switched itself off.

To use this in a real server, the router has to be replaced after every mod has wrapped it and before the first chunk, and the classes that the experiment names would have to be found by shape.
