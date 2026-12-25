# Drop-in bridge contract (`libmchyper.so` ⇄ `mchyper.bridge.Native`)

The library is Blood ([`blood-dropin/`](../blood-dropin/README.md)); the Java side is [`agent/`](../agent/README.md). `Native.java` and `blood-dropin/jni.blood` must declare the same functions. `bun agent/build.ts test` runs the Java suite on the library under Java 8, 17, 21 and 25.

- **Loading:** the library ships inside the jar for Linux (`libmchyper.so`) and Windows (`mchyper.dll`) x86-64-v3 and is written to a temporary file. The CPU is checked first (Linux: `/proc/cpuinfo`; Windows: HotSpot's `UseAVX`, `UseFMA`, `UseBMI2Instructions`). `Native.abiVersion()` must equal `Native.ABI` (2). Any other machine, an older CPU or a mismatch leaves the game stock and says so on the console.
- **Memory:** every buffer crosses as an address and an element count, which Blood sees as a bounds-checked slice. No Java object crosses and Blood never calls back into the JVM. Addresses are trusted: Java passes only direct buffers it holds. Heap arrays are copied through one direct buffer per thread.
- **Traps:** a trap in Blood (an index out of bounds, say) does not stop the JVM: the call ends where it was, its buffers half written, and Java gets 0. So no call may use 0 for success: it answers a count that cannot be 0, or adds to it, and Java treats 0 as "stock does this one".
- **State:** the library keeps none, so there are no handles and any thread may call anything.

| Function | What it returns | Used by the game today |
| --- | --- | --- |
| `compress`, `decompress`, `compressBound` | zlib (1) or raw deflate (0) on whole buffers; `-1` bad data, `-2` output too small. Compressed bytes differ from the JDK's, decompressed bytes do not | the packet codecs, when a rule finds them |
| `trackRow` | one more than the number of hits of one player's range test over n entities, ORed into a bitmap; stock's exact double arithmetic | the per-player tracking sweep |
| `ClimateTreeNative.search` | the leaf `Climate.RTree.search` returns for one point, from a flat preorder copy of the tree (16 doubles per node, a skip index per node) and the last leaf as hint; exact for values below 2^24 | the biome search |
| `TerrainNative.*` | every block of one chunk's terrain, from the tables below | the noise generator's fill loop |
| `octaves` | `PerlinNoise.getValue` at n points, bit for bit | nothing yet |

## Terrain tables

`bridge/TerrainGraph` turns a world's density functions into flat tables once, on its first chunk; `terrain.blood` runs them. Before use every node is computed at 512 points on both sides and every bit must agree.

- **Program:** 8 ints an instruction (operation, target register, three operands, constant, two extras). Registers are columns of doubles, one per point of the batch. A region is one run of instructions for one set of points: flat caches, cell corners, block density, each vein function, the aquifer barrier, and each side of a range choice.
- **`density`:** the corner values of the chunk, then the density of every block in the order the game's loop visits them. Where the corners alone settle a cell it is only marked: 1 no solid block, 2 all solid.
- **`wants`:** marks the aquifer grid cells whose fluid level a block can ask for. Java then calls the game's own `getAquiferStatus` for each, so the level is the game's.
- **`surface`:** preliminary surface heights for a batch of columns. Java puts them in the chunk's own cache before it asks for the fluid levels.
- **`blocks`:** one byte per block: 0 air, 1 the generator's default block, 2 to 7 ore vein blocks, from 8 a fluid state; bit 7 is the fluid update flag.

## Rust-era reference (ABI 1)

Everything below describes the stopped Rust library in `native/`. The arithmetic and snapshot rules still hold; the signatures, handles and timings are not the Blood library's.

## Kernel: `aabbQuery` (entity box queries, e.g. `getEntities(except, box, predicate)`)

For each of `m` query boxes, the indices of the `n` boxes that intersect it, ascending, as CSR: `offsets[q] .. offsets[q+1]` index into `indices`.

- Predicate, exactly `AABB.intersects(AABB)` with the box as `this`: `b.minX < q.maxX && b.maxX > q.minX && b.minY < q.maxY && b.maxY > q.minY && b.minZ < q.maxZ && b.maxZ > q.minZ` (strict; touching boxes do not intersect; any NaN makes it false). With `sectionFilter = 1`, additionally the box's section must lie inside the query's inclusive section range: `q.sx0 <= b.sx <= q.sx1`, same for y and z.
- Why the section filter: stock `getEntities` only looks at entity sections inside a margin around the query (26.3: `posToSectionCoord(minX − 2.0)`, `minY − 4.0`, `minZ − 2.0` to `maxX + 2.0`, `maxY + 0.0`, `maxZ + 2.0`; older versions differ, 1.12 also clamps y), so a large entity stored in a section outside that range is never returned even if its box intersects. Java computes each query's six section bounds with the same code the server uses and passes them; native never models floors or margins, so this works for any version.
- Order: results come back in box-array order. Stock visits sections in one global order (26.3: ascending `SectionPos.asLong` key, the order of `sectionIds`, then each section's own entity order), so if Java fills the box array in that order (and only with accessible, non-empty sections' entities), every query's list is exactly stock's list before the `except`/predicate filter, which Java applies afterwards in the same order. Early-abort consumers just stop reading.
- Layout, boxes (`boxStride` slots): `double minX[], minY[], minZ[], maxX[], maxY[], maxZ[]` then, at byte offset `48 * boxStride`, `int sx[], sy[], sz[]` (the section the entity is stored in; only read when `sectionFilter = 1`).
- Layout, queries (`queryStride` slots): the same six double columns, then at byte offset `48 * queryStride` `int sx0[], sy0[], sz0[], sx1[], sy1[], sz1[]` (only read when `sectionFilter = 1`).
- Output: `offsets` is `m + 1` ints; `indices` has room for `cap` ints. Returns the total number of hits. If that is greater than `cap`, `offsets` is complete but only `cap` indices were written: grow `indices` to the returned total and call again. Returns `ERR_ARGS` on bad arguments.
- Method (no effect on results): a 4-block XZ hash grid built per call by counting sort into aligned SoA buckets, 4 boxes per AVX2 compare; boxes wider than 3 blocks or with coordinates beyond ±2^40 or non-finite are tested against every query, as are unbounded queries, so the result is always the brute-force answer.

## Kernel: `trackXZ` (entity tracking range sweep)

One bit per (player, entity): is the entity within that player's tracking range, with Java's exact double arithmetic. Java then runs the rest of its condition (`broadcastToPlayer`, chunk tracked, add/remove pairing) for each pair, calling the predicate only where the bit is set, which is exactly where Java's `&&` would have called it.

- `TRACK_CIRCLE` (0), 1.18+ `ChunkMap.TrackedEntity.updatePlayer`: `dx = player.x - entity.x; dz = player.z - entity.z; r = (double) Math.min(entityRange, playerRange); dx * dx + dz * dz <= r * r` (two multiplies then one add, never fused).
- `TRACK_SQUARE` (1), 1.14–1.17: `i = Math.min(entityRange, playerRange); dx >= (double) -i && dx <= (double) i && dz >= (double) -i && dz <= (double) i`. For 1.8–1.13's tracker pass the entity's `encodedPos / 4096.0` as its x/z.
- `entityRange` is the entity's int effective range; `playerRange` is the int Java computed for that player (26.3: `getPlayerViewDistance(player) * 16`; 1.16: `(viewDistance - 1) * 16`).
- Layout, players (`playerStride` slots) and entities (`entityStride` slots), each: `double x[], z[]` then at byte offset `16 * stride` `int range[]`.
- Output: `p` rows of `ceil(e / 64)` longs, row `j` at `out + 8 * j * ceil(e / 64)`; bit `i % 64` of word `i / 64` is entity `i`. Returns the number of set bits, or `ERR_ARGS`.
- `seen` (0 = none): a bitmap in the same layout, ORed into the output; must not overlap `out`. Java keeps bit (player, entity) set while the player's connection is in that entity's `seenBy` (flip it where stock adds or removes the pairing, a plain off-heap write). Then the output marks exactly the pairs where stock `updatePlayer` can do something: in range, or currently seen. For every other pair stock computes `flag = false` and calls `seenBy.remove` on an absent key, a no-op, so Java may skip it. This makes the kernel a conservative prefilter: Java still runs the stock method for every marked pair, so its result is stock's by construction.
- Use in 1.18+ `ChunkMap.move(player)` (65.6% of main-thread CPU on vanilla 1.21.1 Super-Heavy per Track 3's profile, about 760 ns per pair in stock): one call per moving player (`p = 1`) over all tracked entities. Entities do not move between ticks except through packet handling (vehicles, teleports), so the entity columns can be written once per tick plus on each such move.

## When native wins (break-even, measured end to end)

Numbers include copying Java objects into the SoA buffers, the JNI call and reading every result back (`cargo run --release -p mchyper --example bench`, Java 21, results under `results/native-bench-*.jsonl`, rows in `PERF.md`). Below the break-even the agent should leave the call in Java.

| kernel | break-even | at Super-Heavy size |
| --- | --- | --- |
| `trackXZ` | ~100–200 pairs (1 × 64: native 177 ns vs Java 146 ns; 4 × 256: 2.9× faster) | 100 players × 5,000 entities: 1.06 ms → 0.15 ms (6.9×) |
| `aabbQuery` | ~400 boxes (128: 2.3× slower; 512: 1.4× faster) | 5,000 boxes × 5,000 queries: 6.7 ms → 1.6 ms (4.2×) |
| `compress` (level 6) | ~1–2 KB per buffer (256 B: 12% slower; 1 KB: even; 4 KB: 1.6× faster) | whole chunks: 2.1× faster, 1.4% smaller |
| `decompress` | every chunk size measured | real region chunks: 3.1× faster |

## Snapshot rule (parity)

The kernels answer against the data as passed. A batch is exact only if nothing it read changes before Java uses the answer the way stock would have computed it at that moment.

- `trackXZ`: safe as one batch per tick in the tracking pass (stock reads positions after all entities have ticked; nothing moves during the sweep). Ranges and positions must be read the same way stock reads them in that pass.
- `aabbQuery`: stock code such as `pushEntities` queries mid-tick while entities move one after another, so one batch at the start of the tick would read stale boxes and is **not** parity-safe there. It is safe only for queries issued against a fixed snapshot (a phase where no box in the batch moves between the copy and the query). A per-query form against a persistent native grid that Java updates when a box changes is the design that fits mid-tick queries; it is not in ABI 1 (see `docs/requests.md`).
