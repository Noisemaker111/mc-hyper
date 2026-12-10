// Whole-buffer zlib backends behind HyperDeflater/HyperInflater: native libdeflate (libmchyper.so), a java.util.zip reference for tests, and a fault injector.
package mchyper.bridge;

import java.util.zip.DataFormatException;
import java.util.zip.Deflater;
import java.util.zip.Inflater;

public abstract class Backend {
    public abstract String name();

    public abstract int compressBound(int len);

    /** Same contract as {@link Native#zlibCompress}. */
    public abstract int compress(byte[] in, int inOff, int inLen, byte[] out, int outOff, int outCap, int level);

    /** Same contract as {@link Native#zlibDecompress}. */
    public abstract long decompress(byte[] in, int inOff, int inLen, byte[] out, int outOff, int outCap);

    public static final long BAD_DATA = -1, TOO_SMALL = -2, TRUNCATED = -3;

    /** libdeflate through JNI. */
    static final class NativeBackend extends Backend {
        @Override public String name() { return "native"; }
        @Override public int compressBound(int len) { return Native.zlibCompressBound(len); }
        @Override public int compress(byte[] in, int inOff, int inLen, byte[] out, int outOff, int outCap, int level) {
            return Native.zlibCompress(in, inOff, inLen, out, outOff, outCap, level);
        }
        @Override public long decompress(byte[] in, int inOff, int inLen, byte[] out, int outOff, int outCap) {
            return Native.zlibDecompress(in, inOff, inLen, out, outOff, outCap);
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
