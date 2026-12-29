// A DataOutput that collects into one reused array, with java.io.DataOutputStream's bytes and exceptions, for the game's own NBT writer.
package mchyper.bridge;

import java.io.DataOutput;
import java.io.IOException;
import java.io.UTFDataFormatException;
import java.nio.ByteBuffer;
import java.util.Arrays;

class NbtOut implements DataOutput {
    byte[] b = new byte[1 << 16];
    int n;
    boolean busy;

    /** Where the next {@code k} bytes go. */
    private int take(int k) {
        int p = n;
        if (k > b.length - p) grow(p + k);
        n = p + k;
        return p;
    }

    private void grow(int need) {
        if (need < 0) throw new OutOfMemoryError("NBT larger than 2 GB");
        b = Arrays.copyOf(b, (int) Math.min(Integer.MAX_VALUE - 8L, Math.max(need, b.length * 2L)));
    }

    /** Forgets the content; an array grown past {@code keep} is dropped. */
    void reset(int keep) {
        n = 0;
        if (b.length > keep) b = new byte[1 << 16];
    }

    // The array is taken before it is named: growing replaces it.
    private void put(int v) {
        int p = take(1);
        b[p] = (byte) v;
    }

    @Override public void write(int v) throws IOException { put(v); }
    @Override public void writeBoolean(boolean v) throws IOException { put(v ? 1 : 0); }
    @Override public void writeByte(int v) throws IOException { put(v); }
    @Override public void writeShort(int v) throws IOException { int p = take(2); b[p] = (byte) (v >>> 8); b[p + 1] = (byte) v; }
    @Override public void writeChar(int v) throws IOException { int p = take(2); b[p] = (byte) (v >>> 8); b[p + 1] = (byte) v; }
    @Override public void writeInt(int v) throws IOException {
        int p = take(4);
        b[p] = (byte) (v >>> 24); b[p + 1] = (byte) (v >>> 16); b[p + 2] = (byte) (v >>> 8); b[p + 3] = (byte) v;
    }
    @Override public void writeLong(long v) throws IOException {
        int p = take(8);
        b[p] = (byte) (v >>> 56); b[p + 1] = (byte) (v >>> 48); b[p + 2] = (byte) (v >>> 40); b[p + 3] = (byte) (v >>> 32);
        b[p + 4] = (byte) (v >>> 24); b[p + 5] = (byte) (v >>> 16); b[p + 6] = (byte) (v >>> 8); b[p + 7] = (byte) v;
    }
    @Override public void writeFloat(float v) throws IOException { writeInt(Float.floatToIntBits(v)); }
    @Override public void writeDouble(double v) throws IOException { writeLong(Double.doubleToLongBits(v)); }
    @Override public void write(byte[] from) throws IOException { write(from, 0, from.length); }

    @Override public void write(byte[] from, int off, int len) throws IOException {
        if (off < 0 || len < 0 || len > from.length - off) throw new IndexOutOfBoundsException();
        int p = take(len);
        System.arraycopy(from, off, b, p, len);
    }

    @Override public void writeBytes(String s) throws IOException {
        for (int i = 0; i < s.length(); i++) put(s.charAt(i));
    }

    @Override public void writeChars(String s) throws IOException {
        for (int i = 0; i < s.length(); i++) writeChar(s.charAt(i));
    }

    @Override public void writeUTF(String s) throws IOException {
        int length = s.length();
        long bytes = length;
        for (int i = 0; i < length; i++) {
            char c = s.charAt(i);
            if (c >= 0x80 || c == 0) bytes += c >= 0x800 ? 2 : 1;
        }
        // Like the JDK: too long writes nothing, which the game's fallback relies on.
        if (bytes > 65535) throw new UTFDataFormatException("encoded string too long: " + bytes + " bytes");
        int p = take(2 + (int) bytes);
        b[p++] = (byte) (bytes >>> 8);
        b[p++] = (byte) bytes;
        if (bytes == length) {
            for (int i = 0; i < length; i++) b[p++] = (byte) s.charAt(i);
            return;
        }
        for (int i = 0; i < length; i++) {
            char c = s.charAt(i);
            if (c < 0x80 && c != 0) {
                b[p++] = (byte) c;
            } else if (c >= 0x800) {
                b[p++] = (byte) (0xE0 | c >> 12);
                b[p++] = (byte) (0x80 | c >> 6 & 0x3F);
                b[p++] = (byte) (0x80 | c & 0x3F);
            } else {
                b[p++] = (byte) (0xC0 | c >> 6);
                b[p++] = (byte) (0x80 | c & 0x3F);
            }
        }
    }
}
