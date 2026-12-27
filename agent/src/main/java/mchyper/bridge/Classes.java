// What a class file could be to the drop-in, from one look by Blood (blood-dropin/classes.blood) as the game loads it. Parsing every
// class in Java instead made HotSpot compile the parser again and again beside the game.
package mchyper.bridge;

import java.nio.ByteBuffer;
import java.nio.charset.Charset;

public final class Classes {
    private Classes() {}

    /** Names zlib; may hold a tracking sweep; may flatten riders; may search biomes; may write a field it does not declare; makes a rule (a Predicate); uses a stream; asks something of a place (three ints); names a place's brightness. */
    public static final long ZIP = 2, SWEEP = 4, RIDERS = 8, CLIMATE = 16, WRITES = 32, RULES = 64, STREAMS = 128, PLACES = 1L << 40, BRIGHT = 1L << 41;
    private static final Charset UTF8 = Charset.forName("UTF-8");
    private static final ThreadLocal<ByteBuffer> SPARE = new ThreadLocal<ByteBuffer>();

    /** 0 when there is no answer: then every check reads the class itself. */
    public static long facts(byte[] b) {
        if (!NativeLib.loaded()) return 0;
        ByteBuffer d = SPARE.get();
        if (d == null || d.capacity() < b.length) SPARE.set(d = ByteBuffer.allocateDirect(Math.max(1 << 16, b.length + b.length / 2)));
        d.clear();
        d.put(b);
        return ClassesNative.facts(Native.address(d), b.length);
    }

    public static boolean may(long facts, long what) { return facts == 0 || (facts & what) != 0; }

    /** The superclass's internal name, or null for none; only for facts that are not 0. */
    public static String superName(long facts, byte[] b) {
        int at = (int) (facts >>> 8);
        return at == 0 ? null : new String(b, at + 2, (b[at] & 255) << 8 | b[at + 1] & 255, UTF8);
    }
}
