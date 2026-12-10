// JNI declarations for libmchyper.so, copied verbatim from docs/bridge.md (Track 2 owns the contract; cargo test compiles this block). Loading lives in NativeLib.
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
