// Whole-buffer zlib backends behind HyperDeflater/HyperInflater: native libdeflate (libmchyper.so), a java.util.zip reference for tests, and a fault injector.
package mchyper.bridge;

import java.util.zip.DataFormatException;
import java.util.zip.Deflater;
import java.util.zip.Inflater;

public abstract class Backend {
    public abstract String name();

    public abstract int compressBound(int len);

    /** zlib-wrapped deflate of in[inOff, +inLen) into out[outOff, +outCap) at level 0..9. Returns bytes written, or -1 when outCap is too small. */
    public abstract int compress(byte[] in, int inOff, int inLen, byte[] out, int outOff, int outCap, int level);

    /**
     * Inflates one complete zlib stream that ends exactly at inOff+inLen. Returns (consumedInput << 32) | written, or
     * BAD_DATA / TOO_SMALL / TRUNCATED; on error the stock Inflater redoes the call.
     */
    public abstract long decompress(byte[] in, int inOff, int inLen, byte[] out, int outOff, int outCap);

    /** Same as {@link #decompress} on direct-buffer addresses; UNSUPPORTED when the backend has no address form. */
    public long decompressAddress(long in, int inLen, long out, int outCap) { return UNSUPPORTED; }

    public static final long BAD_DATA = -1, TOO_SMALL = -2, TRUNCATED = -3, UNSUPPORTED = -4;

    /**
     * libdeflate through Track 2's JNI (docs/bridge.md). Handles are not thread-safe, so each thread keeps its own.
     * The contract's decompress does not report consumed input; a stream counts as ending at the buffer's end only when its
     * Adler-32 trailer is the buffer's last four bytes, otherwise the call goes to stock (which handles trailing data exactly).
     */
    static final class NativeBackend extends Backend {
        private final ThreadLocal<long[]> compressors = new ThreadLocal<long[]>() {
            @Override protected long[] initialValue() { return new long[10]; }
        };
        private final ThreadLocal<long[]> decompressor = new ThreadLocal<long[]>() {
            @Override protected long[] initialValue() { return new long[] {Native.decompressorNew()}; }
        };
        private final ThreadLocal<java.util.zip.Adler32> adlers = new ThreadLocal<java.util.zip.Adler32>() {
            @Override protected java.util.zip.Adler32 initialValue() { return new java.util.zip.Adler32(); }
        };

        private long compressor(int level) {
            long[] c = compressors.get();
            if (c[level] == 0) c[level] = Native.compressorNew(level);
            return c[level];
        }

        @Override public String name() { return "native"; }

        @Override public int compressBound(int len) { return Native.compressBound(compressor(6), Native.FORMAT_ZLIB, len); }

        @Override public int compress(byte[] in, int inOff, int inLen, byte[] out, int outOff, int outCap, int level) {
            long c = compressor(level);
            if (c == 0) return -1;
            int n = Native.compressArray(c, Native.FORMAT_ZLIB, in, inOff, inLen, out, outOff, outCap);
            return n > 0 ? n : -1;
        }

        private static long result(int n, int inLen) {
            if (n >= 0) return ((long) inLen << 32) | n;
            return n == Native.ERR_SHORT_OUTPUT ? TOO_SMALL : BAD_DATA;
        }

        private static int trailer(byte[] b, int end) {
            return ((b[end - 4] & 0xFF) << 24) | ((b[end - 3] & 0xFF) << 16) | ((b[end - 2] & 0xFF) << 8) | (b[end - 1] & 0xFF);
        }

        @Override public long decompress(byte[] in, int inOff, int inLen, byte[] out, int outOff, int outCap) {
            long d = decompressor.get()[0];
            if (d == 0 || inLen < 6) return BAD_DATA;
            int n = Native.decompressArray(d, Native.FORMAT_ZLIB, in, inOff, inLen, out, outOff, outCap);
            if (n >= 0) {
                java.util.zip.Adler32 a = adlers.get();
                a.reset();
                a.update(out, outOff, n);
                if ((int) a.getValue() != trailer(in, inOff + inLen)) return BAD_DATA;
            }
            return result(n, inLen);
        }

        @Override public long decompressAddress(long in, int inLen, long out, int outCap) {
            long d = decompressor.get()[0];
            if (d == 0 || inLen < 6) return BAD_DATA;
            int n = Native.decompress(d, Native.FORMAT_ZLIB, in, inLen, out, outCap);
            return n >= 0 ? ((long) inLen << 32) | n : result(n, inLen);
        }
    }

    /**
     * The same whole-buffer contract implemented with the JDK's own zlib. No speed-up; it lets the patch, the call-sequence
     * emulation and shadow verification be tested on any JVM before or without libmchyper.so.
     */
    static final class JavaBackend extends Backend {
        private final ThreadLocal<Deflater[]> deflaters = new ThreadLocal<Deflater[]>() {
            @Override protected Deflater[] initialValue() { return new Deflater[11]; }
        };
        private final ThreadLocal<Inflater> inflaters = new ThreadLocal<Inflater>() {
            @Override protected Inflater initialValue() { return new Inflater(); }
        };

        @Override public String name() { return "java-reference"; }
        @Override public int compressBound(int len) { return len + (len >>> 12) + (len >>> 14) + (len >>> 25) + 13 + 64; }

        @Override public int compress(byte[] in, int inOff, int inLen, byte[] out, int outOff, int outCap, int level) {
            Deflater[] cache = deflaters.get();
            Deflater d = cache[level + 1];
            if (d == null) cache[level + 1] = d = new Deflater(level);
            d.reset();
            d.setInput(in, inOff, inLen);
            d.finish();
            int n = 0;
            while (!d.finished()) {
                if (n == outCap) return -1;
                n += d.deflate(out, outOff + n, outCap - n);
            }
            return n;
        }

        @Override public long decompress(byte[] in, int inOff, int inLen, byte[] out, int outOff, int outCap) {
            Inflater f = inflaters.get();
            f.reset();
            f.setInput(in, inOff, inLen);
            try {
                int n = 0;
                while (true) {
                    int k = f.inflate(out, outOff + n, outCap - n);
                    n += k;
                    if (f.finished()) return ((long) (inLen - f.getRemaining()) << 32) | n;
                    if (n == outCap) return TOO_SMALL;
                    if (k == 0) return f.needsDictionary() ? BAD_DATA : TRUNCATED;
                }
            } catch (DataFormatException e) {
                return BAD_DATA;
            }
        }
    }

    /** Wraps a backend and corrupts one byte of every result: the deliberately wrong patch that shadow verification must catch. */
    static final class Faulty extends Backend {
        private final Backend inner;
        private final boolean deflate, inflate;
        Faulty(Backend inner, String which) {
            this.inner = inner;
            deflate = which.contains("deflate");
            inflate = which.contains("inflate");
        }
        @Override public String name() { return inner.name() + "+fault"; }
        @Override public int compressBound(int len) { return inner.compressBound(len); }
        @Override public int compress(byte[] in, int inOff, int inLen, byte[] out, int outOff, int outCap, int level) {
            int n = inner.compress(in, inOff, inLen, out, outOff, outCap, level);
            if (deflate && n > 8) out[outOff + n / 2] ^= 0x5A;
            return n;
        }
        @Override public long decompress(byte[] in, int inOff, int inLen, byte[] out, int outOff, int outCap) {
            long r = inner.decompress(in, inOff, inLen, out, outOff, outCap);
            int n = (int) r;
            if (inflate && r >= 0 && n > 0) out[outOff + n / 2] ^= 0x5A;
            return r;
        }
    }
}
