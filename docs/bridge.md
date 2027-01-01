# The contract between the agent and the Blood library

**Paused.** This is part of the Java drop-in, which is on hold. The [terrain tables](#terrain-tables) below are still in use: `blood-overworld` generates its tables in the same layout.

The library (`libmchyper.so`, `mchyper.dll`) is Blood, in [`blood-dropin/`](../blood-dropin/README.md), and exports C functions that Java calls through JNI. The Java side is [`agent/`](../agent/README.md): `bridge/Native.java` and one `bridge/<Name>Native.java` for each kernel. Each of them and its `@export("Java_mchyper_bridge_...")` functions in `blood-dropin/` must declare the same functions. `bun agent/build.ts test` runs the Java tests on the library under Java 8, 17, 21 and 25.

- **Loading.** The library is inside the jar, for x86-64-v3 Linux and Windows, and is written to a temporary file. The processor is checked first (Linux: `/proc/cpuinfo`; Windows: what HotSpot detected). `Native.abiVersion()` must equal `Native.ABI`, so raise both when a signature changes. Any other machine, an older processor or a mismatch leaves the game stock.
- **Memory.** Every buffer crosses as an address and an element count, which Blood sees as a bounds-checked slice. No Java object crosses, and Blood never calls back into the JVM. The addresses are trusted: Java passes only direct buffers it holds.
- **Traps.** A trap in Blood (an index out of bounds, say) does not stop the JVM. The call ends where it was, its buffers half written, and Java gets 0. So no call may use 0 for success: it answers a count that cannot be 0, or adds to it, and Java treats 0 as "stock does this one".
- **State.** The library keeps none. What a kernel needs between calls is in buffers that Java owns, so there are no handles.

`Native` itself has whole-buffer zlib and raw deflate (`compress`, `decompress`, `compressBound`; `-1` is bad data and `-2` an output that is too small), one player's range test over many entities (`trackRow`, which answers one more than the number of hits) and octave noise at many points (`octaves`). Compressed bytes differ from the JDK's; decompressed bytes must not. Every other call is described beside its declaration.

## Terrain tables

`bridge/TerrainGraph` turns a world's density functions into flat tables once, on its first chunk, and `blood-dropin/terrain.blood` runs them. Before use every node is computed at test points on both sides, and every bit must agree. `blood-overworld/oracle` uses the same `TerrainGraph` to generate the tables of the worlds the Blood server makes.

- **Program:** 8 ints an instruction: operation, target register, three operands, constant, two extras. Registers are columns of doubles, one for each point of the batch. A region is one run of instructions for one set of points: flat caches, cell corners, block density, each vein function, the aquifer barrier, and each side of a range choice.
- **`density`:** the corner values of the chunk, then the density of every block in the order the game's loop visits them. Where the corners alone settle a cell it is only marked: 1 no solid block, 2 all solid. One more region gives the most the density can be at each corner; corners below 0 there are left out unless a cell needs them. `have` says of each corner what is known, and carries the edge of a chunk to the chunks beside it.
- **`wants`:** marks the aquifer grid cells whose fluid level a block can ask for. Java then calls the game's own `getAquiferStatus` for each, so the level is the game's.
- **`surface`:** preliminary surface heights for a batch of columns. Java puts them in the chunk's own cache before it asks for the fluid levels.
- **`blocks`:** one byte for each block: 0 air, 1 the generator's default block, 2 to 7 ore vein blocks, from 8 a fluid state; bit 7 is the fluid update flag.
- **`sections`:** those bytes as the game's sections: 4 bits a block, the kinds in the order the loop meets them with their first block and number, the highest block of each column for both height maps, and the blocks that ask for a fluid update. A section with more than 15 kinds beside air leaves the chunk to the game's loop.

## Snapshot rule

An answer is exact only if nothing it read changes before Java uses it, the way stock would have computed it at that moment. Positions copied once a tick are safe for the tracking pass, because stock reads them after every entity has ticked. They are not safe for box queries made while entities move one after another (`pushEntities`), so the boxes in `near.blood` are updated at every move.
