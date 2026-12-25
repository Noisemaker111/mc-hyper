// java.util.zip.InflaterInputStream that reads its whole source and inflates it in one Blood call; anything Blood declines is replayed through the stock stream it extends.
package mchyper.bridge;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.util.Arrays;
import java.util.zip.Inflater;
import java.util.zip.InflaterInputStream;

/** Drop-in for {@code new InflaterInputStream(in)} over one saved chunk. The source ends where the chunk does, so reading it all cannot wait on anything. */
public class HyperInflaterInputStream extends InflaterInputStream {
    private static final Shadow SHADOW = Shadow.of("chunk-load");
    /** Stands in for the stock stream's Inflater until stock is needed; never used. Making a real one is a large part of stock's cost. */
    private static final Inflater UNUSED = new Inflater();

    private static final Spare SOURCE = new Spare(), CONTENT = new Spare();

    private byte[] data;
    private int at, size;
    private boolean stock, closed;

    public HyperInflaterInputStream(InputStream in) {
        super(in, UNUSED, 1);
        if (!Bridge.active() || SHADOW.disabled()) toStock(in);
    }

    private void toStock(InputStream source) {
        stock = true;
        in = source;
        inf = new Inflater();
        buf = new byte[512];
    }

    /** Leaves the content in {@link #data}, or switches this stream to stock over the same bytes. */
    private void load() throws IOException {
        if (closed) throw new IOException("Stream closed");
        if (data != null || stock) return;
        byte[] src = SOURCE.take(in.available() + 1);
        int n = 0;
        try {
            for (int k; (k = in.read(src, n, src.length - n)) >= 0; ) {
                n += k;
                if (n == src.length) src = Arrays.copyOf(src, n * 2);
            }
        } catch (IOException e) {
            // Stock would hand out what came before the failure first, then fail.
            toStock(new java.io.SequenceInputStream(new ByteArrayInputStream(src, 0, n), new Failing(e)));
            return;
        }
        long t0 = System.nanoTime();
        byte[][] to = {CONTENT.take(0)};
        int length = Bridge.backend().inflateInto(src, n, to);
        byte[] out = to[0];
        if (length < 0) {
            CONTENT.give(out);
            SHADOW.fallback();
            toStock(new ByteArrayInputStream(src, 0, n));
            return;
        }
        SHADOW.work(n, length, System.nanoTime() - t0);
        if (SHADOW.sample()) {
            if (!matchesStock(src, n, out, length)) {
                SHADOW.mismatch("a saved chunk of " + n + " bytes inflated to different content than stock");
                toStock(new ByteArrayInputStream(src, 0, n));
                return;
            }
            SHADOW.verified();
        }
        SOURCE.give(src);
        size = length;
        data = out;
    }

    /**
     * For a reader that takes this stream's content straight from memory (NbtFast): the content, when none of it has been
     * handed out yet and it was not left to stock. {@link #size} bytes of it count; reading it consumes nothing.
     */
    byte[] whole() throws IOException {
        if (closed || stock || at != 0) return null;
        load();
        return stock ? null : data;
    }

    int size() { return size; }

    /** Set while a wrapper is being asked which of these it reads from: {asking, answer}. */
    private static final ThreadLocal<HyperInflaterInputStream[]> ASKED = new ThreadLocal<HyperInflaterInputStream[]>();

    /** The stream of this class that {@code wrapper.available()} reaches, or null. */
    static HyperInflaterInputStream behind(InputStream wrapper) throws IOException {
        HyperInflaterInputStream[] answer = new HyperInflaterInputStream[1];
        ASKED.set(answer);
        try {
            wrapper.available();
        } finally {
            ASKED.set(null);
        }
        return answer[0];
    }

    private static boolean matchesStock(byte[] src, int n, byte[] out, int length) {
        Inflater f = new Inflater();
        try {
            f.setInput(src, 0, n);
            byte[] want = new byte[length + 1];
            int k = 0;
            for (int m; k < want.length && (m = f.inflate(want, k, want.length - k)) > 0; ) k += m;
            return f.finished() && k == length && Arrays.equals(Arrays.copyOf(out, length), Arrays.copyOf(want, k));
        } catch (java.util.zip.DataFormatException e) {
            return false;
        } finally {
            f.end();
        }
    }

    @Override public int read() throws IOException {
        load();
        if (stock) return super.read();
        return at < size ? data[at++] & 0xFF : -1;
    }

    @Override public int read(byte[] b, int off, int len) throws IOException {
        load();
        if (stock) return super.read(b, off, len);
        if (b == null) throw new NullPointerException();
        if (off < 0 || len < 0 || len > b.length - off) throw new IndexOutOfBoundsException();
        if (len == 0) return 0;
        if (at == size) return -1;
        int n = Math.min(len, size - at);
        System.arraycopy(data, at, b, off, n);
        at += n;
        return n;
    }

    @Override public long skip(long n) throws IOException {
        if (n < 0) throw new IllegalArgumentException("negative skip length");
        load();
        if (stock) return super.skip(n);
        int k = (int) Math.min(n, size - at);
        at += k;
        return k;
    }

    @Override public int available() throws IOException {
        HyperInflaterInputStream[] asked = ASKED.get();
        if (asked != null) asked[0] = this;
        load();
        if (stock) return super.available();
        return at < size ? 1 : 0;
    }

    @Override public void close() throws IOException {
        if (closed) return;
        closed = true;
        CONTENT.give(data);
        data = null;
        if (stock) inf.end();
        in.close();
    }

    private static final class Failing extends InputStream {
        private final IOException why;
        Failing(IOException why) { this.why = why; }
        @Override public int read() throws IOException { throw why; }
    }
}
