// java.util.zip.Inflater that inflates one whole zlib stream per setInput in one backend call; any other pattern or any backend error runs the stock Inflater it extends.
package mchyper.bridge;

import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.nio.ByteBuffer;
import java.util.zip.DataFormatException;
import java.util.zip.Inflater;

/**
 * Drop-in for {@code new Inflater(...)} in discovered packet decoders. Fast path: setInput(whole compressed packet), one
 * inflate() into a buffer at least as large as the content, reset(). The backend inflates into a scratch buffer and only a
 * complete, successful stream is copied out, so on any error (bad data, short buffer, truncated input) the caller's buffer is
 * untouched and the stock Inflater redoes the call with its exact results and exceptions. Sampled calls also run a stock
 * Inflater and must match byte for byte, with the same count, finished() and getRemaining().
 */
public class HyperInflater extends Inflater {
    private static final int FRESH = 0, DONE = 1, STOCK = 2;
    private static final Shadow SHADOW = Shadow.of("inflate");
    private static final ThreadLocal<Inflater> CHECK = new ThreadLocal<Inflater>() {
        @Override protected Inflater initialValue() { return new Inflater(); }
    };
    private static final MethodHandle SUPER_SET_INPUT_BUF = special("setInput", void.class, ByteBuffer.class);
    private static final MethodHandle SUPER_INFLATE_BUF = special("inflate", int.class, ByteBuffer.class);
    private static final MethodHandle SUPER_SET_DICT_BUF = special("setDictionary", void.class, ByteBuffer.class);

    private final boolean eligible;
    private int mode;
    private boolean superTouched, hasInput, ended;
    private byte[] inArr;
    private int inOff, inLen;
    private ByteBuffer inBuf;
    private byte[] scratch = new byte[0], inScratch = new byte[0];
    private long consumed, written;
    private int adler = 1;

    public HyperInflater() { this(false); }

    public HyperInflater(boolean nowrap) {
        super(nowrap);
        eligible = !nowrap;
        mode = eligible && Bridge.active() && !SHADOW.disabled() ? FRESH : STOCK;
    }

    private static MethodHandle special(String name, Class<?> ret, Class<?>... args) {
        try {
            return MethodHandles.lookup().findSpecial(Inflater.class, name, MethodType.methodType(ret, args), HyperInflater.class);
        } catch (Throwable t) {
            return null;
        }
    }

    private static RuntimeException rethrow(Throwable t) {
        if (t instanceof RuntimeException) throw (RuntimeException) t;
        if (t instanceof Error) throw (Error) t;
        throw new IllegalStateException(t);
    }

    private void toStock() {
        if (mode == STOCK) return;
        if (mode == DONE) {
            // The stream already ended natively; stock would only report finished. Keep emulating that state.
            return;
        }
        mode = STOCK;
        superTouched = true;
        if (hasInput) {
            if (inBuf != null) {
                try {
                    SUPER_SET_INPUT_BUF.invokeExact(this, inBuf);
                } catch (Throwable t) {
                    throw rethrow(t);
                }
            } else super.setInput(inArr, inOff, inLen);
        }
        inArr = null;
        inBuf = null;
    }

    private int heldLength() { return inBuf != null ? inBuf.remaining() : inLen; }

    /**
     * Inflates the held input into scratch[0, cap). Returns the byte count, or -1 when the stock Inflater must take this call.
     */
    private int inflateHeld(int cap) {
        Backend b = Bridge.backend();
        if (b == null || SHADOW.disabled()) return -1;
        long t0 = System.nanoTime();
        byte[] src;
        int off, len = heldLength();
        if (inBuf != null) {
            if (inBuf.hasArray() && !inBuf.isReadOnly()) {
                src = inBuf.array();
                off = inBuf.arrayOffset() + inBuf.position();
            } else {
                if (inScratch.length < len) inScratch = new byte[Math.max(len, 8192)];
                inBuf.duplicate().get(inScratch, 0, len);
                src = inScratch;
                off = 0;
            }
        } else {
            src = inArr;
            off = inOff;
        }
        if (scratch.length < cap) scratch = new byte[Math.max(cap, 8192)];
        long r = b.decompress(src, off, len, scratch, 0, cap);
        if (r < 0) {
            SHADOW.fallback();
            return -1;
        }
        int n = (int) r, used = (int) (r >>> 32);
        if (used < 6 || used > len) {
            SHADOW.fallback();
            return -1;
        }
        if (SHADOW.sample() && !matchesStock(src, off, len, cap, n, used)) {
            SHADOW.mismatch("inflating " + len + " compressed bytes gave different content than the stock Inflater");
            return -1;
        }
        consumed = used;
        written = n;
        adler = ((src[off + used - 4] & 0xFF) << 24) | ((src[off + used - 3] & 0xFF) << 16) | ((src[off + used - 2] & 0xFF) << 8) | (src[off + used - 1] & 0xFF);
        if (inBuf != null) inBuf.position(inBuf.position() + used);
        else {
            inOff += used;
            inLen -= used;
        }
        mode = DONE;
        SHADOW.work(len, n, System.nanoTime() - t0);
        return n;
    }

    /**
     * Zero-copy path: direct input and output buffers go to native by address. Only for calls the shadow does not sample
     * (sampled calls take the copying path so the result can be compared before the caller sees it). Returns -1 to decline.
     */
    private int inflateDirect(ByteBuffer o) {
        Backend b = Bridge.backend();
        if (b == null || SHADOW.disabled() || inBuf == null || !inBuf.isDirect() || !o.isDirect() || SHADOW.peekSample()) return -1;
        long t0 = System.nanoTime();
        long src = Native.address(inBuf), dst = Native.address(o);
        int len = inBuf.remaining(), cap = o.remaining();
        if (src == 0 || dst == 0 || len < 6) return -1;
        long r = b.decompressAddress(src + inBuf.position(), len, dst + o.position(), cap);
        if (r == Backend.UNSUPPORTED) return -1;
        if (r < 0) { SHADOW.fallback(); return -1; }
        int n = (int) r;
        // The stream must end exactly at the input's end: its Adler-32 trailer is the last four input bytes.
        java.util.zip.Adler32 a = ADLER.get();
        a.reset();
        ByteBuffer outView = o.duplicate();
        outView.limit(o.position() + n);
        a.update(outView);
        int lim = inBuf.limit();
        int trailer = ((inBuf.get(lim - 4) & 0xFF) << 24) | ((inBuf.get(lim - 3) & 0xFF) << 16) | ((inBuf.get(lim - 2) & 0xFF) << 8) | (inBuf.get(lim - 1) & 0xFF);
        if ((int) a.getValue() != trailer) { SHADOW.fallback(); return -1; }
        SHADOW.count();
        consumed = len;
        written = n;
        adler = trailer;
        inBuf.position(lim);
        o.position(o.position() + n);
        mode = DONE;
        SHADOW.work(len, n, System.nanoTime() - t0);
        return n;
    }

    private static final ThreadLocal<java.util.zip.Adler32> ADLER = new ThreadLocal<java.util.zip.Adler32>() {
        @Override protected java.util.zip.Adler32 initialValue() { return new java.util.zip.Adler32(); }
    };

    private boolean matchesStock(byte[] src, int off, int len, int cap, int n, int used) {
        Inflater f = CHECK.get();
        f.reset();
        f.setInput(src, off, len);
        byte[] ref = new byte[cap];
        try {
            int k = f.inflate(ref, 0, cap);
            if (k != n || !f.finished() || f.getRemaining() != len - used) return false;
        } catch (DataFormatException e) {
            return false;
        }
        for (int i = 0; i < n; i++) if (ref[i] != scratch[i]) return false;
        SHADOW.verified();
        return true;
    }

    // ---- Inflater API ----

    @Override public void setInput(byte[] b, int off, int len) {
        if (mode == FRESH && !hasInput) {
            if (b == null) throw new NullPointerException();
            if (off < 0 || len < 0 || off > b.length - len) throw new ArrayIndexOutOfBoundsException();
            inArr = b;
            inOff = off;
            inLen = len;
            hasInput = true;
            return;
        }
        toStock();
        if (mode == DONE) { SHADOW.unsupported("setInput after the stream ended"); return; }
        super.setInput(b, off, len);
    }

    @Override public void setInput(byte[] b) { setInput(b, 0, b.length); }

    /** Overrides Inflater.setInput(ByteBuffer) on Java 11+. */
    public void setInput(ByteBuffer b) {
        if (mode == FRESH && !hasInput) {
            if (b == null) throw new NullPointerException();
            inBuf = b;
            hasInput = true;
            return;
        }
        toStock();
        if (mode == DONE) { SHADOW.unsupported("setInput after the stream ended"); return; }
        try {
            SUPER_SET_INPUT_BUF.invokeExact(this, b);
        } catch (Throwable t) {
            throw rethrow(t);
        }
    }

    @Override public void setDictionary(byte[] b, int off, int len) { toStock(); super.setDictionary(b, off, len); }

    @Override public void setDictionary(byte[] b) { toStock(); super.setDictionary(b); }

    public void setDictionary(ByteBuffer b) {
        toStock();
        try {
            SUPER_SET_DICT_BUF.invokeExact(this, b);
        } catch (Throwable t) {
            throw rethrow(t);
        }
    }

    @Override public int getRemaining() {
        if (mode == FRESH) return hasInput ? heldLength() : 0;
        if (mode == DONE) return heldLength();
        return super.getRemaining();
    }

    @Override public boolean needsInput() {
        if (mode == FRESH || mode == DONE) return getRemaining() <= 0; // stock: true exactly when no input is left
        return super.needsInput();
    }

    @Override public boolean needsDictionary() { return mode == STOCK && super.needsDictionary(); }

    @Override public boolean finished() {
        if (mode == DONE) return true;
        if (mode == FRESH) return false;
        return super.finished();
    }

    @Override public int inflate(byte[] b, int off, int len) throws DataFormatException {
        if (mode == FRESH && hasInput) {
            if (b == null) throw new NullPointerException();
            if (off < 0 || len < 0 || off > b.length - len) throw new ArrayIndexOutOfBoundsException();
            int n = inflateHeld(len);
            if (n >= 0) {
                System.arraycopy(scratch, 0, b, off, n);
                return n;
            }
            toStock();
        }
        if (mode == DONE) {
            if (b == null) throw new NullPointerException();
            if (off < 0 || len < 0 || off > b.length - len) throw new ArrayIndexOutOfBoundsException();
            return 0;
        }
        toStock();
        return super.inflate(b, off, len);
    }

    @Override public int inflate(byte[] b) throws DataFormatException { return inflate(b, 0, b.length); }

    /** Overrides Inflater.inflate(ByteBuffer) on Java 11+. */
    public int inflate(ByteBuffer o) throws DataFormatException {
        if (mode == FRESH && hasInput && o != null && !o.isReadOnly()) {
            int d = inflateDirect(o);
            if (d >= 0) return d;
            int n = inflateHeld(o.remaining());
            if (n >= 0) {
                o.put(scratch, 0, n);
                return n;
            }
            toStock();
        }
        if (mode == DONE && o != null && !o.isReadOnly()) return 0;
        toStock();
        try {
            return (int) SUPER_INFLATE_BUF.invokeExact(this, o);
        } catch (Throwable t) {
            if (t instanceof DataFormatException) throw (DataFormatException) t;
            throw rethrow(t);
        }
    }

    @Override public int getAdler() { return mode == DONE ? adler : mode == FRESH ? 1 : super.getAdler(); }

    @Override public int getTotalIn() { return (int) getBytesRead(); }

    @Override public long getBytesRead() { return mode == DONE ? consumed : mode == FRESH ? 0 : super.getBytesRead(); }

    @Override public int getTotalOut() { return (int) getBytesWritten(); }

    @Override public long getBytesWritten() { return mode == DONE ? written : mode == FRESH ? 0 : super.getBytesWritten(); }

    @Override public void reset() {
        if (superTouched || mode == STOCK) super.reset();
        superTouched = hasInput = false;
        inArr = null;
        inBuf = null;
        consumed = written = 0;
        adler = 1;
        mode = eligible && !ended && Bridge.active() && !SHADOW.disabled() ? FRESH : STOCK;
    }

    @Override public void end() {
        mode = STOCK;
        ended = true;
        inArr = null;
        inBuf = null;
        scratch = inScratch = new byte[0];
        super.end();
    }
}
