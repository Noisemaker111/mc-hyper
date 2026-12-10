// Java side of the JNI bridge to libmchyper.so (contract: docs/bridge.md). Never relocated; loads the library once from the bootstrap loader, stock fallback if absent.
package mchyper.bridge;

import java.io.File;

public final class Native {
    /** Bumped when a native signature or buffer layout in docs/bridge.md changes; the library must report the same number. */
    public static final int ABI = 1;

    private static volatile boolean loaded;
    private static volatile String status = "not loaded";

    private Native() {}

    // ---- native methods (implemented by native/mchyper, see docs/bridge.md) ----

    /** The ABI version the library was built for. */
    static native int abi();

    /** Upper bound of a zlib-wrapped deflate of {@code len} bytes. */
    static native int zlibCompressBound(int len);

    /**
     * zlib-wrapped (RFC 1950) deflate of in[inOff, inOff+inLen) into out[outOff, outOff+outCap) at zlib level -1..9 (-1 means 6).
     * Returns bytes written, or -1 when outCap is too small. Never throws, never keeps the arrays.
     */
    static native int zlibCompress(byte[] in, int inOff, int inLen, byte[] out, int outOff, int outCap, int level);

    /**
     * Inflates one complete zlib stream from in[inOff, inOff+inLen) into out[outOff, outOff+outCap).
     * Returns (consumedInput << 32) | written on success; -1 bad data, -2 output larger than outCap, -3 input ends before the stream.
     */
    static native long zlibDecompress(byte[] in, int inOff, int inLen, byte[] out, int outOff, int outCap);

    // ---- loading ----

    /** Loads the library from {@code path} (or next to the agent jar when null). Returns whether native calls are usable. */
    public static synchronized boolean load(String path, File agentJar) {
        if (loaded) return true;
        File f = path != null ? new File(path) : agentJar == null ? null : new File(agentJar.getParentFile(), "libmchyper.so");
        if (f == null || !f.isFile()) {
            status = "no library at " + f;
            return false;
        }
        try {
            System.load(f.getAbsolutePath());
            int abi = abi();
            if (abi != ABI) {
                status = f + " has ABI " + abi + ", agent needs " + ABI;
                return false;
            }
            loaded = true;
            status = "loaded " + f;
            return true;
        } catch (Throwable t) {
            status = f + ": " + t;
            return false;
        }
    }

    public static boolean loaded() { return loaded; }

    public static String status() { return status; }
}
