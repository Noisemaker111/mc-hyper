// java.util.zip.DeflaterOutputStream that keeps what is written and deflates it in one Blood call when finished; past a size limit, or when Blood declines, the stock stream it extends takes over.
package mchyper.bridge;

import java.io.IOException;
import java.io.OutputStream;
import java.util.Arrays;
import java.util.zip.Deflater;
import java.util.zip.DeflaterOutputStream;

/** Drop-in for {@code new DeflaterOutputStream(out)} over one saved chunk. The compressed bytes differ from stock's; what they inflate to does not. */
public class HyperDeflaterOutputStream extends DeflaterOutputStream {
    private static final Shadow SHADOW = Shadow.of("chunk-save");
    /** See HyperInflaterInputStream.UNUSED. */
    private static final Deflater UNUSED = new Deflater();
    /** The game's own limit on a chunk is far below this; anything larger streams through stock rather than sitting in memory. */
    private static final int LIMIT = 1 << 26;

    private static final Spare HELD = new Spare(), PACKED = new Spare();

    private byte[] held = HELD.take(1 << 15);
    private int n;
    private boolean stock, finished, closed;

    public HyperDeflaterOutputStream(OutputStream out) {
        super(out, UNUSED, 1);
        if (!Bridge.active() || SHADOW.disabled()) stock = begin();
    }

    private boolean begin() {
        def = new Deflater();
        buf = new byte[512];
        return true;
    }

    private void toStock() throws IOException {
        stock = begin();
        byte[] h = held;
        held = null;
        super.write(h, 0, n);
    }

    @Override public void write(int b) throws IOException { write(new byte[] {(byte) b}, 0, 1); }

    @Override public void write(byte[] b, int off, int len) throws IOException {
        if (stock) { super.write(b, off, len); return; }
        if (finished) throw new IOException("write beyond end of stream");
        if ((off | len | (off + len) | (b.length - (off + len))) < 0) throw new IndexOutOfBoundsException();
        if (len > LIMIT - n) { toStock(); super.write(b, off, len); return; }
        if (len > held.length - n) held = Arrays.copyOf(held, Math.max(held.length * 2, n + len));
        System.arraycopy(b, off, held, n, len);
        n += len;
    }

    @Override public void finish() throws IOException {
        if (finished) return;
        if (!stock) {
            long t0 = System.nanoTime();
            byte[][] to = {PACKED.take(0)};
            int size = SHADOW.disabled() ? -1 : Bridge.backend().deflateInto(held, n, to);
            byte[] z = size > 0 ? to[0] : null;
            if (z != null) {
                SHADOW.work(n, size, System.nanoTime() - t0);
                if (SHADOW.sample()) {
                    if (HyperDeflaterOutputStream.inflatesTo(z, size, held, n)) SHADOW.verified();
                    else { SHADOW.mismatch("a chunk of " + n + " bytes did not inflate back to what was written"); z = null; }
                }
            } else SHADOW.fallback();
            if (z != null) {
                finished = true;
                HELD.give(held);
                held = null;
                out.write(z, 0, size);
                PACKED.give(z);
                return;
            }
            toStock();
        }
        finished = true;
        super.finish();
    }

    private static boolean inflatesTo(byte[] z, int size, byte[] want, int n) {
        java.util.zip.Inflater f = new java.util.zip.Inflater();
        try {
            f.setInput(z, 0, size);
            byte[] got = new byte[n + 1];
            int k = 0;
            for (int m; k < got.length && (m = f.inflate(got, k, got.length - k)) > 0; ) k += m;
            return f.finished() && k == n && Arrays.equals(Arrays.copyOf(got, n), Arrays.copyOf(want, n));
        } catch (java.util.zip.DataFormatException e) {
            return false;
        } finally {
            f.end();
        }
    }

    /** Stock without syncFlush only flushes the stream below, as this does. */
    @Override public void flush() throws IOException { out.flush(); }

    @Override public void close() throws IOException {
        if (closed) return;
        try {
            finish();
        } finally {
            closed = true;
            if (stock) def.end();
        }
        out.close();
    }
}
