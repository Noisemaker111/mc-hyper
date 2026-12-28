// A packet's list of long numbers (a chunk section's blocks, its light's masks, its heights): FriendlyByteBuf writes each through three objects that
// check their bounds again. Here the bytes are copied at once. No Blood: the JDK's own copy between a list and a buffer is one machine loop already.
package net.minecraft.network;

import io.netty.buffer.ByteBuf;
import java.nio.*;
import mchyper.bridge.Longs;

public final class HyperLongs {
    private HyperLongs() {}

    /** Below this many the game's loop is as quick. */
    private static final int FEW = 8;

    /** Whether a kind of buffer leaves single numbers to the game's class, which hands them to the buffer inside. */
    private static final ClassValue<Boolean> PLAIN = new ClassValue<Boolean>() {
        @Override protected Boolean computeValue(Class<?> c) {
            try {
                return c.getMethod("writeLong", long.class).getDeclaringClass() == FriendlyByteBuf.class;
            } catch (Throwable t) { return false; }
        }
    };

    /** Writes them all where the buffer is, or nothing: then the game does. */
    static boolean write(FriendlyByteBuf by, ByteBuf to, long[] all) {
        if (all.length < FEW || all.length > 1 << 24 || !Longs.PART.on()) return false;
        if (!PLAIN.get(by.getClass()) || to.order() != ByteOrder.BIG_ENDIAN) { Longs.PART.fallback(); return false; }
        int n = all.length * 8;
        to.ensureWritable(n);
        if (to.nioBufferCount() != 1) { Longs.PART.fallback(); return false; }
        int at = to.writerIndex();
        to.nioBuffer(at, n).order(ByteOrder.BIG_ENDIAN).asLongBuffer().put(all);
        if (Longs.PART.sample() && !same(to, at, all)) { Longs.PART.mismatch("numbers were not written as the game writes them"); return false; }
        to.writerIndex(at + n);
        return true;
    }

    private static boolean same(ByteBuf in, int at, long[] all) {
        Longs.PART.verified();
        for (int i = 0; i < all.length; i++) if (in.getLong(at + i * 8) != all[i]) return false;
        return true;
    }
}
