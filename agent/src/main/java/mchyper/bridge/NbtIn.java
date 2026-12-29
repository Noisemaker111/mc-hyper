// A DataInput over bytes already in memory, with java.io.DataInputStream's results and exceptions, for the game's own NBT reader.
package mchyper.bridge;

import java.io.DataInput;
import java.io.DataInputStream;
import java.io.EOFException;
import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.charset.Charset;

class NbtIn implements DataInput {
    private static final Charset LATIN1 = Charset.forName("ISO-8859-1");
    /** Strings the thread has read lately, by hash: chunk after chunk repeats the same keys and block names, so each is made once. */
    static final class Names {
        private static final int LONGEST = 64;
        private final String[] held = new String[4096];

        String of(byte[] b, int at, int n, int hash) {
            if (n > LONGEST) return new String(b, at, n, LATIN1);
            int slot = (hash ^ (hash >>> 16)) & (held.length - 1);
            String s = held[slot];
            if (s != null && s.length() == n) {
                int i = 0;
                while (i < n && s.charAt(i) == b[at + i]) i++;
                if (i == n) return s;
            }
            return held[slot] = new String(b, at, n, LATIN1);
        }
    }

    private byte[] b;
    private int end;
    private final Names names;
    int at;
    boolean busy;

    NbtIn(byte[] bytes, int length, Names names) {
        b = bytes;
        end = length;
        this.names = names;
    }

    void reset(byte[] bytes, int length) {
        b = bytes;
        end = length;
        at = 0;
        busy = true;
    }

    void release() {
        b = null;
        busy = false;
    }

    /** Where the next {@code n} bytes start; past the content is DataInputStream's EOFException. */
    private int take(int n) throws EOFException {
        int p = at;
        if (n > end - p) {
            at = end;
            throw new EOFException();
        }
        at = p + n;
        return p;
    }

    @Override public byte readByte() throws IOException { return b[take(1)]; }
    @Override public int readUnsignedByte() throws IOException { return b[take(1)] & 0xFF; }
    @Override public boolean readBoolean() throws IOException { return b[take(1)] != 0; }
    @Override public short readShort() throws IOException { int p = take(2); return (short) (((b[p] & 0xFF) << 8) | (b[p + 1] & 0xFF)); }
    @Override public int readUnsignedShort() throws IOException { int p = take(2); return ((b[p] & 0xFF) << 8) | (b[p + 1] & 0xFF); }
    @Override public char readChar() throws IOException { int p = take(2); return (char) (((b[p] & 0xFF) << 8) | (b[p + 1] & 0xFF)); }
    @Override public int readInt() throws IOException {
        int p = take(4);
        return ((b[p] & 0xFF) << 24) | ((b[p + 1] & 0xFF) << 16) | ((b[p + 2] & 0xFF) << 8) | (b[p + 3] & 0xFF);
    }
    @Override public long readLong() throws IOException {
        int p = take(8);
        return ((b[p] & 0xFFL) << 56) | ((b[p + 1] & 0xFFL) << 48) | ((b[p + 2] & 0xFFL) << 40) | ((b[p + 3] & 0xFFL) << 32)
            | ((b[p + 4] & 0xFFL) << 24) | ((b[p + 5] & 0xFFL) << 16) | ((b[p + 6] & 0xFFL) << 8) | (b[p + 7] & 0xFFL);
    }
    @Override public float readFloat() throws IOException { return Float.intBitsToFloat(readInt()); }
    @Override public double readDouble() throws IOException { return Double.longBitsToDouble(readLong()); }

    @Override public void readFully(byte[] to) throws IOException { readFully(to, 0, to.length); }

    @Override public void readFully(byte[] to, int off, int len) throws IOException {
        if (off < 0 || len < 0 || len > to.length - off) throw new IndexOutOfBoundsException();
        if (len > end - at) {
            System.arraycopy(b, at, to, off, end - at);
            at = end;
            throw new EOFException();
        }
        System.arraycopy(b, at, to, off, len);
        at += len;
    }

    @Override public int skipBytes(int n) {
        int k = Math.max(0, Math.min(n, end - at));
        at += k;
        return k;
    }

    @Override public String readUTF() throws IOException {
        // Not through the read methods: the checked form counts each of those against the stock stream.
        int start = at, p0 = take(2), n = ((b[p0] & 0xFF) << 8) | (b[p0 + 1] & 0xFF);
        int p = at, hash = 0;
        if (n <= end - p) {
            int i = 0;
            // Modified UTF-8 is one byte per char for 1..127 only; anything else takes the JDK's decoder.
            while (i < n && b[p + i] > 0) hash = 31 * hash + b[p + i++];
            if (i == n) {
                at = p + n;
                return names.of(b, p, n, hash);
            }
        }
        // A plain reader of the same bytes, so the decoder's own reads do not pass through a subclass twice.
        NbtIn rest = new NbtIn(b, end, names);
        rest.at = start;
        try {
            return DataInputStream.readUTF(rest);
        } finally {
            at = rest.at;
        }
    }

    @Override public String readLine() throws IOException {
        StringBuilder s = new StringBuilder();
        boolean any = false;
        while (at < end) {
            any = true;
            char c = (char) (b[at++] & 0xFF);
            if (c == '\n') break;
            if (c == '\r') {
                if (at < end && b[at] == '\n') at++;
                break;
            }
            s.append(c);
        }
        return any ? s.toString() : null;
    }
}
