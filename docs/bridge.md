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

`bridge/TerrainGraph` turns a world's density functions into flat tables once, on its first chunk; `terrain.blood` runs them. Before use every node is computed at 512 points (sums, products and the like at 64) on both sides and every bit must agree.

- **Program:** 8 ints an instruction (operation, target register, three operands, constant, two extras). Registers are columns of doubles, one per point of the batch. A region is one run of instructions for one set of points: flat caches, cell corners, block density, each vein function, the aquifer barrier, and each side of a range choice.
- **`density`:** the corner values of the chunk, then the density of every block in the order the game's loop visits them. Where the corners alone settle a cell it is only marked: 1 no solid block, 2 all solid. One more region gives the most the density can be at each corner; corners below 0 there are left out unless a cell needs them. `have` says of each corner what is known, and carries the edge of a chunk to the chunks beside it.
- **`wants`:** marks the aquifer grid cells whose fluid level a block can ask for. Java then calls the game's own `getAquiferStatus` for each, so the level is the game's.
- **`surface`:** preliminary surface heights for a batch of columns. Java puts them in the chunk's own cache before it asks for the fluid levels.
- **`blocks`:** one byte per block: 0 air, 1 the generator's default block, 2 to 7 ore vein blocks, from 8 a fluid state; bit 7 is the fluid update flag.
- **`sections`:** those bytes as the game's sections: 4 bits a block, the kinds in the order the loop meets them with their first block and number, the highest block of each column for both height maps, and the blocks that ask for a fluid update. A section with more than 15 kinds beside air leaves the chunk to the game's loop.

## Snapshot rule

An answer is exact only if nothing it read changes before Java uses it, the way stock would have computed it at that moment. Positions copied once a tick are safe for the tracking pass, because stock reads them after every entity has ticked. They are not safe for box queries made while entities move one after another (`pushEntities`).
