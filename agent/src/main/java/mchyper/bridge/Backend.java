// Whole-buffer zlib backends behind HyperDeflater/HyperInflater: Blood's deflate (libmchyper.so), a java.util.zip reference for tests, and a fault injector.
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

    /**
     * The whole content of the zlib stream in in[0, len) into out[0], which is replaced when it is too small. Returns the
     * content's length, or -1 when stock must take it (bad data, or more than 64 MB).
     */
    public int inflateInto(byte[] in, int len, byte[][] out) {
        for (long cap = Math.max(out[0].length, Math.max(1L << 16, len * 8L)); cap <= 1L << 26; cap *= 4) {
            if (out[0].length < cap) out[0] = new byte[(int) cap];
            long r = decompress(in, 0, len, out[0], 0, out[0].length);
            if (r >= 0) return (int) r;
            if (r != TOO_SMALL) return -1;
        }
        return -1;
    }

    /** in[0, len) as one zlib stream at the JDK's default level into out[0], replaced when too small. Returns its length, or -1. */
    public int deflateInto(byte[] in, int len, byte[][] out) {
        int cap = compressBound(len);
        if (out[0].length < cap) out[0] = new byte[cap];
        return compress(in, 0, len, out[0], 0, out[0].length, 6);
    }

    public static final long BAD_DATA = -1, TOO_SMALL = -2, TRUNCATED = -3, UNSUPPORTED = -4;

    /**
     * Blood's deflate (blood-dropin/compression.blood). Heap arrays go through one direct buffer per thread. decompress does
     * not report consumed input; a stream counts as ending at the buffer's end only when its Adler-32 trailer is the
     * buffer's last four bytes, otherwise the call goes to stock (which handles trailing data exactly).
     */
    static final class NativeBackend extends Backend {
        /** A thread's input and output buffers with their addresses; each grows to the largest call seen. */
        private static final class Scratch {
            java.nio.ByteBuffer in = java.nio.ByteBuffer.allocateDirect(1 << 16), out = java.nio.ByteBuffer.allocateDirect(1 << 16);
            long inAt = Native.address(in), outAt = Native.address(out);

            void fit(int i, int o) {
                if (in.capacity() < i) { in = java.nio.ByteBuffer.allocateDirect(grow(i)); inAt = Native.address(in); }
                if (out.capacity() < o) { out = java.nio.ByteBuffer.allocateDirect(grow(o)); outAt = Native.address(out); }
            }

            static int grow(int n) { return n > 1 << 29 ? n : Integer.highestOneBit(n) << 1; }
        }

        private final ThreadLocal<Scratch> scratch = new ThreadLocal<Scratch>() {
            @Override protected Scratch initialValue() { return new Scratch(); }
        };
        private final ThreadLocal<java.util.zip.Adler32> adlers = new ThreadLocal<java.util.zip.Adler32>() {
            @Override protected java.util.zip.Adler32 initialValue() { return new java.util.zip.Adler32(); }
        };

        @Override public String name() { return "blood"; }

        @Override public int compressBound(int len) { return Native.compressBound(len); }

        // The casts keep these calls on java.nio.Buffer, which Java 8 has and Java 9's covariant overrides hide.
        private static void put(java.nio.ByteBuffer b, byte[] a, int off, int len) {
            ((java.nio.Buffer) b).clear();
            b.put(a, off, len);
        }

        private static void get(java.nio.ByteBuffer b, byte[] a, int off, int len) {
            ((java.nio.Buffer) b).clear();
            b.get(a, off, len);
        }

        @Override public int compress(byte[] in, int inOff, int inLen, byte[] out, int outOff, int outCap, int level) {
            Scratch s = scratch.get();
            s.fit(inLen, outCap);
            put(s.in, in, inOff, inLen);
            int n = (int) Native.compress(Native.FORMAT_ZLIB, level, s.inAt, inLen, s.outAt, outCap);
            if (n <= 0) return -1;
            get(s.out, out, outOff, n);
            return n;
        }

        private static long result(long n, int inLen) {
            if (n > 0) return ((long) inLen << 32) | n;      // 0: empty data or a trap in Blood; the JDK decides
            return n == Native.ERR_SHORT_OUTPUT ? TOO_SMALL : BAD_DATA;
        }

        private static int trailer(byte[] b, int end) {
            return ((b[end - 4] & 0xFF) << 24) | ((b[end - 3] & 0xFF) << 16) | ((b[end - 2] & 0xFF) << 8) | (b[end - 1] & 0xFF);
        }

        @Override public long decompress(byte[] in, int inOff, int inLen, byte[] out, int outOff, int outCap) {
            if (inLen < 6) return BAD_DATA;
            Scratch s = scratch.get();
            s.fit(inLen, outCap);
            put(s.in, in, inOff, inLen);
            int n = (int) Native.decompress(Native.FORMAT_ZLIB, s.inAt, inLen, s.outAt, outCap);
            if (n >= 0) {
                get(s.out, out, outOff, n);
                java.util.zip.Adler32 a = adlers.get();
                a.reset();
                a.update(out, outOff, n);
                if ((int) a.getValue() != trailer(in, inOff + inLen)) return BAD_DATA;
            }
            return result(n, inLen);
        }

        // Straight from the direct buffer into the caller's array.
        @Override public int inflateInto(byte[] in, int len, byte[][] out) {
            if (len < 6) return -1;
            Scratch s = scratch.get();
            s.fit(len, (int) Math.min(1L << 26, Math.max(1L << 16, len * 8L)));
            put(s.in, in, 0, len);
            while (true) {
                long n = Native.decompress(Native.FORMAT_ZLIB, s.inAt, len, s.outAt, s.out.capacity());
                if (n > 0) {
                    if (out[0].length < n) out[0] = new byte[Scratch.grow((int) n)];
                    get(s.out, out[0], 0, (int) n);
                    return (int) n;
                }
                if (n != Native.ERR_SHORT_OUTPUT || s.out.capacity() >= 1 << 26) return -1;
                s.fit(len, s.out.capacity() * 2 + 1 > 1 << 26 ? 1 << 26 : s.out.capacity() * 2 + 1);
            }
        }

        @Override public int deflateInto(byte[] in, int len, byte[][] out) {
            Scratch s = scratch.get();
            int cap = compressBound(len);
            s.fit(len, cap);
            put(s.in, in, 0, len);
            long n = Native.compress(Native.FORMAT_ZLIB, 6, s.inAt, len, s.outAt, cap);
            if (n <= 0) return -1;
            if (out[0].length < n) out[0] = new byte[Scratch.grow((int) n)];
            get(s.out, out[0], 0, (int) n);
            return (int) n;
        }

        @Override public long decompressAddress(long in, int inLen, long out, int outCap) {
            if (inLen < 6) return BAD_DATA;
            return result(Native.decompress(Native.FORMAT_ZLIB, in, inLen, out, outCap), inLen);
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
