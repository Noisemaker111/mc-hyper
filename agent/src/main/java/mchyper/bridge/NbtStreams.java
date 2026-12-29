// What the patched NBT methods call: swap the stream for memory where that cannot be told apart, and settle up with the stream afterwards.
package mchyper.bridge;

import java.io.DataInput;
import java.io.DataInputStream;
import java.io.DataOutput;
import java.io.DataOutputStream;
import java.io.FilterInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.util.Arrays;
import mchyper.agent.Log;

public final class NbtStreams {
    private static final Shadow LOAD = Shadow.of("nbt-load"), SAVE = Shadow.of("nbt-save");
    /** A thread's written NBT is kept up to this size. */
    private static final int KEEP = 1 << 22;
    private static final ThreadLocal<NbtOut> OUT = new ThreadLocal<NbtOut>() {
        @Override protected NbtOut initialValue() { return new NbtOut(); }
    };
    private static final ThreadLocal<NbtIn.Names> NAMES = new ThreadLocal<NbtIn.Names>() {
        @Override protected NbtIn.Names initialValue() { return new NbtIn.Names(); }
    };
    private static final ThreadLocal<NbtIn> IN = new ThreadLocal<NbtIn>() {
        @Override protected NbtIn initialValue() { return new NbtIn(null, 0, NAMES.get()); }
    };
    private static final Field INNER = open(FilterInputStream.class, "in", "reading NBT stays on the stream");
    /** Whether a stream class has the shape of a plain read-ahead buffer: an InputStream of its own with one source, a byte[] and two ints. */
    private static final ClassValue<Boolean> BUFFERS = new ClassValue<Boolean>() {
        @Override protected Boolean computeValue(Class<?> type) {
            if (type.getSuperclass() != InputStream.class) return false;
            int sources = 0, arrays = 0, ints = 0, other = 0;
            for (Field f : type.getDeclaredFields()) {
                if (Modifier.isStatic(f.getModifiers())) continue;
                if (f.getType() == InputStream.class) sources++;
                else if (f.getType() == byte[].class) arrays++;
                else if (f.getType() == int.class) ints++;
                else other++;
            }
            return sources == 1 && arrays == 1 && ints == 2 && other == 0;
        }
    };

    private NbtStreams() {}

    private static Field open(Class<?> type, String name, String otherwise) {
        try {
            Field f = type.getDeclaredField(name);
            f.setAccessible(true);
            return f;
        } catch (Throwable t) {
            Log.info(otherwise + ": " + t);
            return null;
        }
    }

    /** The whole-chunk stream a DataInputStream reads from, directly or through one buffer. A buffer's source is asked for, not reached into: the game's module need not be open. */
    private static HyperInflaterInputStream behind(DataInput in) throws IOException {
        if (INNER == null || in == null || in.getClass() != DataInputStream.class) return null;
        Object s;
        try {
            s = INNER.get(in);
        } catch (IllegalAccessException e) {
            throw new IllegalStateException(e);
        }
        if (s == null) return null;
        if (s.getClass() == HyperInflaterInputStream.class) return (HyperInflaterInputStream) s;
        return BUFFERS.get(s.getClass()) ? HyperInflaterInputStream.behind((InputStream) s) : null;
    }

    /** The reader the game's NBT code gets in place of {@code in}: memory when the content is already there and none of it was taken. */
    public static DataInput in(DataInput in) throws IOException {
        if (LOAD.disabled()) return in;
        HyperInflaterInputStream chunk = behind(in);
        if (chunk == null) return in;
        byte[] content = chunk.whole();
        if (content == null) return in;
        if (!LOAD.sample()) {
            NbtIn held = IN.get();
            if (!held.busy) { held.reset(content, chunk.size()); return held; }
            return new NbtIn(content, chunk.size(), NAMES.get());
        }
        return new NbtCheckedIn(content, chunk.size(), NAMES.get(), in, LOAD);
    }

    /** Takes from the real stream what was read from memory, so whoever reads it next is where stock would be. */
    public static void inDone(DataInput real, DataInput used) throws IOException {
        if (real == used) return;
        if (used instanceof NbtCheckedIn) {
            if (!((NbtCheckedIn) used).differed) LOAD.verified();
            return;
        }
        NbtIn mem = (NbtIn) used;
        int left = mem.at;
        mem.release();
        DataInputStream stream = (DataInputStream) real;
        while (left > 0) {
            int k = stream.skipBytes(left);
            if (k <= 0) throw new IOException("could not advance an NBT stream past " + left + " bytes already read");
            left -= k;
        }
    }

    /** The writer the game's NBT code gets in place of {@code out}: memory, for a DataOutputStream this thread is not already filling. */
    public static DataOutput out(DataOutput out) {
        if (SAVE.disabled() || out == null || out.getClass() != DataOutputStream.class) return out;
        NbtOut held = OUT.get();
        if (held.busy) return out;
        if (SAVE.sample()) held = new NbtCheckedOut();
        else {
            held.reset(KEEP);
            held.busy = true;
        }
        return held;
    }

    /** Writes what was collected, in one call. It runs when the game's writer threw too: stock would have written the part before. */
    public static void outDone(DataOutput real, DataOutput used) throws IOException {
        if (real == used) return;
        NbtOut held = (NbtOut) used;
        try {
            if (held instanceof NbtCheckedOut) {
                byte[] want = ((NbtCheckedOut) held).bytes.toByteArray();
                if (Arrays.equals(want, Arrays.copyOf(held.b, held.n))) SAVE.verified();
                else SAVE.mismatch("writing " + want.length + " bytes of NBT to memory gave other bytes than DataOutputStream");
                real.write(want, 0, want.length);
            } else real.write(held.b, 0, held.n);
        } finally {
            held.busy = false;
        }
    }
}
