// The sampled form of NbtIn: every read is also made on the game's own stream, through whatever wraps the chunk, and the game gets that value if they differ.
package mchyper.bridge;

import java.io.DataInput;
import java.io.IOException;
import java.util.Arrays;

final class NbtCheckedIn extends NbtIn {
    private final DataInput stock;
    private final Shadow shadow;
    boolean differed;

    NbtCheckedIn(byte[] bytes, int length, Names names, DataInput stock, Shadow shadow) {
        super(bytes, length, names);
        this.stock = stock;
        this.shadow = shadow;
    }

    // Stock reads first: where it fails, its exception is the one the game gets.
    private <T> T same(T want, T got) {
        if (!want.equals(got)) differ("reading NBT from memory gave " + got + " where the stream gives " + want);
        return want;
    }

    private void differ(String what) {
        differed = true;
        shadow.mismatch(what);
    }

    /** The memory side of one read; running out where the stream did not is a difference, not an error for the game. */
    private interface Read<T> { T from() throws IOException; }

    private <T> T compare(T want, Read<T> memory) {
        if (differed) return want;
        try {
            return same(want, memory.from());
        } catch (IOException e) {
            differ("reading NBT from memory failed where the stream did not: " + e);
            return want;
        }
    }

    @Override public byte readByte() throws IOException { return compare(stock.readByte(), () -> super.readByte()); }
    @Override public int readUnsignedByte() throws IOException { return compare(stock.readUnsignedByte(), () -> super.readUnsignedByte()); }
    @Override public boolean readBoolean() throws IOException { return compare(stock.readBoolean(), () -> super.readBoolean()); }
    @Override public short readShort() throws IOException { return compare(stock.readShort(), () -> super.readShort()); }
    @Override public int readUnsignedShort() throws IOException { return compare(stock.readUnsignedShort(), () -> super.readUnsignedShort()); }
    @Override public char readChar() throws IOException { return compare(stock.readChar(), () -> super.readChar()); }
    @Override public int readInt() throws IOException { return compare(stock.readInt(), () -> super.readInt()); }
    @Override public long readLong() throws IOException { return compare(stock.readLong(), () -> super.readLong()); }
    @Override public String readUTF() throws IOException { return compare(stock.readUTF(), () -> super.readUTF()); }
    @Override public void readFully(byte[] to, int off, int len) throws IOException {
        stock.readFully(to, off, len);
        if (differed) return;
        byte[] got = new byte[len];
        try {
            super.readFully(got, 0, len);
        } catch (IOException e) {
            differ("reading an NBT array from memory failed where the stream did not: " + e);
            return;
        }
        if (!Arrays.equals(got, Arrays.copyOfRange(to, off, off + len))) differ("reading a " + len + "-byte NBT array from memory gave other bytes than the stream");
    }

    @Override public int skipBytes(int n) {
        try {
            int k = stock.skipBytes(n);
            super.skipBytes(k);
            return k;
        } catch (IOException e) {
            throw new IllegalStateException(e);
        }
    }
}
