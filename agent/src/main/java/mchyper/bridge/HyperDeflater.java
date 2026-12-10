// java.util.zip.Deflater that compresses a whole setInput+finish buffer in one backend call; any other call pattern runs the stock Deflater it extends.
package mchyper.bridge;

import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.nio.ByteBuffer;
import java.util.zip.DataFormatException;
import java.util.zip.Deflater;
import java.util.zip.Inflater;

/**
 * Drop-in for {@code new Deflater(...)} in discovered packet encoders. The fast path is the JDK contract every Minecraft
 * version uses: setInput(whole buffer), finish(), deflate() until finished(), reset(). The whole input goes through one
 * backend call (libdeflate); the zlib stream is drained from an internal buffer. Bytes may differ from zlib's, the inflated
 * content may not: sampled calls inflate the result with the stock Inflater and compare. Every other sequence (streaming
 * input, flushes, dictionaries, strategies, nowrap) hands the same calls to the stock Deflater this class extends.
 */
public class HyperDeflater extends Deflater {
    private static final int FRESH = 0, READY = 1, STOCK = 2;
    private static final byte[] EMPTY = new byte[0];
    private static final Shadow SHADOW = Shadow.of("deflate");
    private static final ThreadLocal<Inflater> CHECK = new ThreadLocal<Inflater>() {
        @Override protected Inflater initialValue() { return new Inflater(); }
    };
    private static final ThreadLocal<byte[][]> SCRATCH = new ThreadLocal<byte[][]>() {
        @Override protected byte[][] initialValue() { return new byte[1][]; }
    };
    private static final MethodHandle SUPER_SET_INPUT_BUF = special("setInput", void.class, ByteBuffer.class);
    private static final MethodHandle SUPER_DEFLATE_BUF = special("deflate", int.class, ByteBuffer.class, int.class);
    private static final MethodHandle SUPER_SET_DICT_BUF = special("setDictionary", void.class, ByteBuffer.class);

    private final boolean eligible;
    private int mode;
    private int level;
    private boolean superTouched, finishCalled, hasInput, ended;
    private byte[] inArr;
    private int inOff, inLen;
    private ByteBuffer inBuf;
    private byte[] out = EMPTY;
    private int outPos, outLen;
    private long bytesRead, bytesWritten;
    private int adler = 1;

    public HyperDeflater() { this(DEFAULT_COMPRESSION, false); }

    public HyperDeflater(int level) { this(level, false); }

    public HyperDeflater(int level, boolean nowrap) {
        super(level, nowrap);
        this.level = level;
        eligible = !nowrap;
        mode = eligible && Bridge.active() && !SHADOW.disabled() ? FRESH : STOCK;
    }

    private static MethodHandle special(String name, Class<?> ret, Class<?>... args) {
        try {
            return MethodHandles.lookup().findSpecial(Deflater.class, name, MethodType.methodType(ret, args), HyperDeflater.class);
        } catch (Throwable t) {
            return null; // Java 8: the ByteBuffer overloads do not exist, so nothing can call them
        }
    }

    private static RuntimeException rethrow(Throwable t) {
        if (t instanceof RuntimeException) throw (RuntimeException) t;
        if (t instanceof Error) throw (Error) t;
        throw new IllegalStateException(t);
    }

    // ---- switching to the stock Deflater ----

    /** Replays what this instance holds into the stock Deflater; afterwards every call is stock. */
    private void toStock() {
        if (mode == STOCK) return;
        if (mode == READY) {
            if (outPos > 0) {
                // Native bytes already left this object; stock cannot continue them. Keep serving them, stop patching new instances.
                SHADOW.unsupported("call after compressed bytes were drained");
                return;
            }
            out = EMPTY;
            outLen = 0;
            bytesRead = 0;
            adler = 1;
        }
        mode = STOCK;
        superTouched = true;
        if (hasInput) {
            if (inBuf != null) superSetInput(inBuf);
            else super.setInput(inArr, inOff, inLen);
        }
        if (finishCalled) super.finish();
        inArr = null;
        inBuf = null;
    }

    private void superSetInput(ByteBuffer b) {
        try {
            SUPER_SET_INPUT_BUF.invokeExact(this, b);
        } catch (Throwable t) {
            throw rethrow(t);
        }
    }

    // ---- the fast path ----

    /** Compresses the held input in one backend call. Returns false when this call must go to stock instead. */
    private boolean compressHeld() {
        Backend b = Bridge.backend();
        if (b == null || SHADOW.disabled()) return false;
        long t0 = System.nanoTime();
        byte[] src;
        int off, len;
        if (inBuf != null) {
            len = inBuf.remaining();
            if (inBuf.hasArray() && !inBuf.isReadOnly()) {
                src = inBuf.array();
                off = inBuf.arrayOffset() + inBuf.position();
            } else {
                byte[][] s = SCRATCH.get();
                if (s[0] == null || s[0].length < len) s[0] = new byte[Math.max(len, 8192)];
                src = s[0];
                off = 0;
                inBuf.duplicate().get(src, 0, len);
            }
        } else {
            src = inArr;
            off = inOff;
            len = inLen;
        }
        if (len < Bridge.minDeflate) return false; // below this libdeflate is no faster than zlib (Track 2, docs/requests.md)
        int cap = b.compressBound(len);
        if (cap <= 0) return false;
        if (out.length < cap) out = new byte[Math.max(cap, 1024)];
        int lvl = level == DEFAULT_COMPRESSION ? 6 : level;
        int n = b.compress(src, off, len, out, 0, cap, lvl);
        if (n < 6) {
            SHADOW.fallback();
            return false;
        }
        if (SHADOW.sample() && !roundTrips(src, off, len, out, n)) {
            SHADOW.mismatch("inflating the patched stream of " + len + " bytes did not give back the input");
            return false;
        }
        outPos = 0;
        outLen = n;
        bytesRead = len;
        adler = ((out[n - 4] & 0xFF) << 24) | ((out[n - 3] & 0xFF) << 16) | ((out[n - 2] & 0xFF) << 8) | (out[n - 1] & 0xFF);
        if (inBuf != null) inBuf.position(inBuf.limit());
        inArr = null;
        inBuf = null;
        mode = READY;
        SHADOW.work(len, n, System.nanoTime() - t0);
        return true;
    }

    /** Shadow check: the stock Inflater must turn the patched stream back into exactly the input, consuming all of it. */
    private static boolean roundTrips(byte[] src, int off, int len, byte[] z, int zlen) {
        Inflater f = CHECK.get();
        f.reset();
        f.setInput(z, 0, zlen);
        byte[] back = new byte[len + 1];
        try {
            int n = 0;
            while (!f.finished() && n <= len) {
                int k = f.inflate(back, n, back.length - n);
                if (k == 0 && (f.needsInput() || f.needsDictionary())) break;
                n += k;
            }
            if (!f.finished() || n != len || f.getRemaining() != 0) return false;
        } catch (DataFormatException e) {
            return false;
        }
        for (int i = 0; i < len; i++) if (back[i] != src[off + i]) return false;
        SHADOW.verified();
        return true;
    }

    private int drain(byte[] b, int off, int len) {
        int n = Math.min(len, outLen - outPos);
        System.arraycopy(out, outPos, b, off, n);
        outPos += n;
        bytesWritten += n;
        return n;
    }

    // ---- Deflater API ----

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
        super.setInput(b, off, len);
    }

    @Override public void setInput(byte[] b) { setInput(b, 0, b.length); }

    /** Overrides Deflater.setInput(ByteBuffer) on Java 11+. */
    public void setInput(ByteBuffer b) {
        if (mode == FRESH && !hasInput) {
            if (b == null) throw new NullPointerException();
            inBuf = b;
            hasInput = true;
            return;
        }
        toStock();
        superSetInput(b);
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

    @Override public void setStrategy(int strategy) {
        if (strategy != DEFAULT_STRATEGY) toStock();
        super.setStrategy(strategy);
        superTouched = true;
    }

    @Override public void setLevel(int level) {
        super.setLevel(level); // validates like stock
        superTouched = true;
        this.level = level;
    }

    @Override public boolean needsInput() {
        if (mode == FRESH) return !hasInput || (inBuf != null ? inBuf.remaining() == 0 : inLen == 0);
        if (mode == READY) return true;
        return super.needsInput();
    }

    @Override public void finish() {
        if (mode == FRESH) { finishCalled = true; return; }
        if (mode == READY) return;
        super.finish();
    }

    @Override public boolean finished() {
        if (mode == READY) return outPos == outLen;
        if (mode == FRESH) return false;
        return super.finished();
    }

    @Override public int deflate(byte[] b, int off, int len, int flush) {
        if (mode == FRESH && finishCalled && hasInput && flush == NO_FLUSH) {
            if (b == null) throw new NullPointerException();
            if (off < 0 || len < 0 || off > b.length - len) throw new ArrayIndexOutOfBoundsException();
            if (!compressHeld()) toStock();
        }
        if (mode == READY) {
            if (b == null) throw new NullPointerException();
            if (off < 0 || len < 0 || off > b.length - len) throw new ArrayIndexOutOfBoundsException();
            if (flush != NO_FLUSH && flush != SYNC_FLUSH && flush != FULL_FLUSH) throw new IllegalArgumentException();
            return drain(b, off, len);
        }
        toStock();
        return super.deflate(b, off, len, flush);
    }

    @Override public int deflate(byte[] b, int off, int len) { return deflate(b, off, len, NO_FLUSH); }

    @Override public int deflate(byte[] b) { return deflate(b, 0, b.length, NO_FLUSH); }

    /** Overrides Deflater.deflate(ByteBuffer, int) on Java 11+. */
    public int deflate(ByteBuffer o, int flush) {
        if (mode == FRESH && finishCalled && hasInput && flush == NO_FLUSH && o != null && !o.isReadOnly()) {
            if (!compressHeld()) toStock();
        }
        if (mode == READY && o != null && !o.isReadOnly()) {
            int n = Math.min(o.remaining(), outLen - outPos);
            o.put(out, outPos, n);
            outPos += n;
            bytesWritten += n;
            return n;
        }
        toStock();
        try {
            return (int) SUPER_DEFLATE_BUF.invokeExact(this, o, flush);
        } catch (Throwable t) {
            throw rethrow(t);
        }
    }

    public int deflate(ByteBuffer o) { return deflate(o, NO_FLUSH); }

    @Override public int getAdler() { return mode == READY ? adler : mode == FRESH ? 1 : super.getAdler(); }

    @Override public int getTotalIn() { return (int) getBytesRead(); }

    @Override public long getBytesRead() { return mode == READY ? bytesRead : mode == FRESH ? 0 : super.getBytesRead(); }

    @Override public int getTotalOut() { return (int) getBytesWritten(); }

    @Override public long getBytesWritten() { return mode == READY ? bytesWritten : mode == FRESH ? 0 : super.getBytesWritten(); }

    @Override public void reset() {
        if (superTouched || mode == STOCK) super.reset();
        superTouched = false;
        finishCalled = hasInput = false;
        inArr = null;
        inBuf = null;
        outPos = outLen = 0;
        bytesRead = bytesWritten = 0;
        adler = 1;
        mode = eligible && !ended && Bridge.active() && !SHADOW.disabled() ? FRESH : STOCK;
    }

    @Override public void end() {
        mode = STOCK;
        ended = true;
        out = EMPTY;
        inArr = null;
        inBuf = null;
        super.end();
    }
}
