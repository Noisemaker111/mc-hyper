# Native bridge contract (`libmchyper.so` ⇄ `mchyper.bridge.Native`)

> **Frozen reference (legacy stack).** The JNI bridge (`native/`, `libmchyper.so`, Java `agent/`) is archived. The pure-Blood server runs no JVM and does not use it. Current status: [README](../README.md).

Owner: Track 2 (`native/mchyper`). Track 1 owns the Java class; its `native` declarations must be exactly the block under "Java declarations" below. `cargo test -p mchyper` compiles that block verbatim, calls every method from real Java 8, 17, 21 and 25 JVMs, and fails if a declaration and an exported JNI symbol disagree, so this file cannot drift from the library.

## Loading and versioning

- Java loads the library with a plain `System.load(absolutePath)` (works on Java 8+; no `System.loadLibrary` path games). Class name `mchyper.bridge.Native` is fixed and must never be relocated or shaded, because JNI symbol names encode it.
- First call after loading: `Native.abiVersion()`. If it differs from `Native.ABI`, the agent leaves everything stock. The ABI number bumps on any change to a symbol, signature, buffer layout or meaning; there are no compatible additions.
- `cpuFeatures()` reports what the library will run: bit 0 AVX2, bit 1 FMA, bit 2 BMI2, bit 8 (`CPU_AVX2_ACTIVE`) set when the AVX2 kernels are in use. Without AVX2 every kernel runs its scalar reference path (same results, slower); the agent may decide not to patch at all in that case. `MCHYPER_SCALAR=1` in the environment or `forceScalar(true)` forces the scalar path (for A/B and parity runs).
- Every entry point validates counts, strides and handles and returns `ERR_ARGS` (−3) instead of crashing. Addresses are trusted like `sun.misc.Unsafe`: a wrong address crashes the JVM, so the agent passes only addresses of buffers it allocated.
- Handles (`compressorNew`, `decompressorNew`, `kernelContextNew`) are not thread-safe: one per thread (Netty event loop, server thread), reused across calls. A kernel context grows its scratch to the largest batch it has seen and then never allocates again.

## Memory

All bulk data crosses as raw addresses of off-heap memory, never Java arrays or objects, so a call costs one JNI crossing (~10–20 ns) regardless of size.

- `allocAligned(bytes)` returns a direct `ByteBuffer` over 64-byte-aligned, zeroed native memory (null on failure). Java must call `.order(ByteOrder.nativeOrder())` before using typed views and free it with `freeAligned(buf)` exactly once. `address(buf)` gives the base address of any direct buffer (0 for heap buffers). Get addresses once at allocation, not per call.
- Layouts are structure-of-arrays (SoA): a block of `stride` slots per column, columns back to back. Use a `stride` that is a multiple of 4 (8 for int columns is not needed; ints follow the doubles at a 32-byte-aligned offset when `stride % 4 == 0`). `n <= stride`; only the first `n` of each column are read.
- All values are little-endian native `double` (f64) or `int` (i32), written by Java through `DoubleBuffer`/`IntBuffer` views or `Unsafe`.

## Compression (formats and parity)

- `format`: `FORMAT_RAW` (0) raw deflate, `FORMAT_ZLIB` (1) zlib wrapper (what `new Deflater(level)` writes, used for packets and region type 2), `FORMAT_GZIP` (2) gzip (region type 1, `.dat` files).
- Levels 0–12 (libdeflate); 1–9 correspond to `Deflater` levels by speed/ratio, 6 is `Deflater`'s default. Map Java's `-1` to 6.
- Compressed bytes differ from zlib's output. The receiver (client, region reader) decompresses, so what matters is that decompression gives identical bytes; `cargo test` proves both directions against the JDK's own `Inflater`/`Deflater` on real region chunks. The parity oracle must compare decompressed packets, not compressed bytes.
- `compress` returns bytes written, 0 if `dstCap` was too small (size the output with `compressBound`), `ERR_ARGS` on bad arguments. `decompress` returns bytes written, `ERR_BAD_DATA` (−1), `ERR_SHORT_OUTPUT` (−2: grow and retry; for packets the exact size is known from the VarInt header) or `ERR_ARGS`.
- Whole buffers only: libdeflate has no streaming API, which matches Minecraft's use (one packet or one chunk per call).
- `compressArray`/`decompressArray` take `byte[]` ranges (pinned with `GetPrimitiveArrayCritical`) for callers that only have heap arrays, such as region I/O; prefer the address forms on direct Netty buffers.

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

## FFM fast path (Java 22+)

Every native method has a plain C twin with the same arguments minus `JNIEnv`/`jclass` (`mchyper_abi_version`, `mchyper_cpu_features`, `mchyper_force_scalar`, `mchyper_alloc_aligned`, `mchyper_free_aligned` (takes the address), `mchyper_compressor_new`/`_free`, `mchyper_compress_bound`, `mchyper_compress`, `mchyper_decompressor_new`/`_free`, `mchyper_decompress`, `mchyper_kernel_ctx_new`/`_free`, `mchyper_aabb_query`, `mchyper_track_xz`; handles and addresses are `long`/pointers). A `Linker.nativeLinker().downcallHandle(lookup.find(name), desc, Linker.Option.critical(false))` on these skips the JNI transition bookkeeping. JNI stays the path on Java 8–21; both call the same code.

## Java declarations

```java
package mchyper.bridge;

import java.nio.ByteBuffer;

/** Bindings to libmchyper.so. Contract, layouts and parity rules: docs/bridge.md. */
public final class Native {
    private Native() {}

    /** Must equal abiVersion(), or the agent keeps the server stock. */
    public static final int ABI = 1;

    public static final int CPU_AVX2 = 1, CPU_FMA = 2, CPU_BMI2 = 4, CPU_AVX2_ACTIVE = 0x100;
    public static final int FORMAT_RAW = 0, FORMAT_ZLIB = 1, FORMAT_GZIP = 2;
    public static final int ERR_BAD_DATA = -1, ERR_SHORT_OUTPUT = -2, ERR_ARGS = -3;
    public static final int TRACK_CIRCLE = 0, TRACK_SQUARE = 1;

    public static native int abiVersion();
    public static native int cpuFeatures();
    public static native void forceScalar(boolean on);

    public static native ByteBuffer allocAligned(long bytes);
    public static native void freeAligned(ByteBuffer buf);
    public static native long address(ByteBuffer buf);

    public static native long compressorNew(int level);
    public static native void compressorFree(long compressor);
    public static native int compressBound(long compressor, int format, int srcLen);
    public static native int compress(long compressor, int format, long src, int srcLen, long dst, int dstCap);
    public static native int compressArray(long compressor, int format, byte[] src, int srcOff, int srcLen, byte[] dst, int dstOff, int dstCap);
    public static native long decompressorNew();
    public static native void decompressorFree(long decompressor);
    public static native int decompress(long decompressor, int format, long src, int srcLen, long dst, int dstCap);
    public static native int decompressArray(long decompressor, int format, byte[] src, int srcOff, int srcLen, byte[] dst, int dstOff, int dstCap);

    public static native long kernelContextNew();
    public static native void kernelContextFree(long ctx);
    public static native int aabbQuery(long ctx, int sectionFilter, long boxes, int n, int boxStride, long queries, int m, int queryStride, long offsets, long indices, int cap);
    public static native long trackXZ(long ctx, int shape, long players, int p, int playerStride, long entities, int e, int entityStride, long seen, long out);
}
```
