// JNI declarations for libmchyper.so, the Blood engine library (blood-dropin/jni.blood). Contract: docs/bridge.md. Loading lives in NativeLib.
package mchyper.bridge;

import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.nio.ByteBuffer;

/** Buffers cross as (address, element count) pairs; Blood sees each as a bounds-checked slice. */
public final class Native {
    private Native() {}

    /** Must equal abiVersion(), or the agent keeps the server stock. */
    public static final int ABI = 2;

    public static final int FORMAT_RAW = 0, FORMAT_ZLIB = 1;
    public static final int ERR_BAD_DATA = -1, ERR_SHORT_OUTPUT = -2;

    public static native int abiVersion();

    public static native int compressBound(int srcLen);
    /** Bytes written, or ERR_SHORT_OUTPUT. */
    public static native long compress(int format, int level, long src, long srcLen, long dst, long dstCap);
    /** Bytes written, ERR_BAD_DATA or ERR_SHORT_OUTPUT. */
    public static native long decompress(int format, long src, long srcLen, long dst, long dstCap);

    /** Octave noise at n points: PerlinNoise.getValue(x * scale, y * scale, z * scale), bit for bit. */
    public static native void octaves(long table, long tableLen, long perms, long permsLen, double scale,
        long xs, long nx, long ys, long ny, long zs, long nz, long out, long nout);

    /** ORs the in-range bit of each entity into row and returns how many bits row then holds. */
    public static native long trackRow(double px, double pz, int range,
        long xs, long nx, long zs, long nz, long ranges, long nr, long row, long words);

    private static final MethodHandle ADDRESS = addressHandle();

    private static MethodHandle addressHandle() {
        try {
            // Java 9+: NativeAccess exported this package to the agent's module.
            return MethodHandles.lookup().findVirtual(Class.forName("sun.nio.ch.DirectBuffer"), "address", MethodType.methodType(long.class))
                .asType(MethodType.methodType(long.class, ByteBuffer.class));
        } catch (ReflectiveOperationException e) {
            throw new ExceptionInInitializerError(e);
        }
    }

    /** Address of a direct buffer's memory; 0 for a heap buffer. */
    public static long address(ByteBuffer b) {
        if (b == null || !b.isDirect()) return 0;
        try {
            return (long) ADDRESS.invokeExact(b);
        } catch (Throwable t) {
            throw new IllegalStateException(t);
        }
    }
}
