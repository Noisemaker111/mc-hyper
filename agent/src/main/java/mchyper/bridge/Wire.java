// Packet batches: what the class beside the game's network code (src/game/.../HyperWire) needs from the drop-in, and that class's definition.
package mchyper.bridge;

import java.lang.invoke.MethodHandles;
import java.nio.*;
import java.util.*;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.zip.Inflater;
import mchyper.agent.Log;

public final class Wire {
    private Wire() {}

    private static final Shadow SHADOW = Shadow.of("net-protocol.batch");
    private static final Set<String> PROVED = Collections.newSetFromMap(new ConcurrentHashMap<String, Boolean>());
    private static final String[] NEEDED = { "PacketBundleUnpacker", "PacketEncoder", "CompressionEncoder", "Varint21LengthFieldPrepender" };
    private static final Set<String> SAID = Collections.newSetFromMap(new ConcurrentHashMap<String, Boolean>());
    private static volatile String refused;
    private static volatile boolean ready;

    public static void proved(String simpleName) { PROVED.add(simpleName); }

    public static void refuse(String why) { if (refused == null) { refused = why; Log.info("packets stay stock: " + why); } }

    /** A connection whose handlers are not the game's own keeps the game's path; said once a reason. */
    public static boolean refuse(Object connection, String why) {
        if (SAID.add(why)) Log.info("a connection's packets stay stock: " + why);
        SHADOW.fallback();
        return false;
    }

    /** Run by the patched unpacker's class initialiser: defines the batch classes in its package and loader. */
    public static boolean define(MethodHandles.Lookup in) {
        try {
            for (String n : new String[] { "HyperWireDone", "HyperWire" }) {
                java.io.InputStream s = mchyper.agent.Resources.open("mchyper/game/" + n + ".bin");
                java.io.ByteArrayOutputStream o = new java.io.ByteArrayOutputStream();
                byte[] b = new byte[8192];
                try { for (int k; (k = s.read(b)) > 0; ) o.write(b, 0, k); } finally { s.close(); }
                MethodHandles.Lookup.class.getMethod("defineClass", byte[].class).invoke(in, (Object) o.toByteArray());
            }
            return true;
        } catch (Throwable t) {
            refuse("defining the batch classes: " + (t.getCause() != null ? t.getCause() : t));
            return false;
        }
    }

    public static boolean on() {
        if (ready) return !SHADOW.disabled();
        if (refused != null) return false;
        for (String n : NEEDED) if (!PROVED.contains(n)) return false; // not loaded yet, or not the game's code
        return ready = true;
    }

    public static boolean splitter(Class<?> c) { return c.getName().equals("net.neoforged.neoforge.network.filters.GenericPacketSplitter") && PROVED.contains("GenericPacketSplitter"); }

    public static RuntimeException quiet(String s) { return new Quiet(s); }

    private static final class Quiet extends RuntimeException { Quiet(String s) { super(s, null, false, false); } }

    public static void left() { SHADOW.fallback(); }

    // ---- packet classes ----

    private static final class Seen { final AtomicInteger n = new AtomicInteger(); volatile boolean stock; }

    private static final ClassValue<Seen> CLASSES = new ClassValue<Seen>() { @Override protected Seen computeValue(Class<?> c) { return new Seen(); } };

    /** The first 4 packets of a class and one in 1,024 after that are compared. A class that differed once is always asked, and always refused. */
    public static boolean unsure(Class<?> c) {
        Seen s = CLASSES.get(c);
        if (s.stock) return true;
        int n = s.n.incrementAndGet();
        return n <= 4 || (n & 1023) == 0;
    }

    public static boolean same(Class<?> c, boolean same) {
        Seen s = CLASSES.get(c);
        if (!same && !s.stock) { s.stock = true; Log.info("packets of " + c.getName() + " stay stock: their encoder depends on the buffer it is given"); }
        return !s.stock;
    }

    // ---- batches ----

    public static long address(ByteBuffer b) { return Native.address(b); }

    /** More than any batch of these packets can take: stored blocks when nothing compresses, headers and lengths. */
    public static long room(int size, ByteBuffer lens, int n, int threshold) { return size + size / 1000L + n * 32L + 1024; }

    public static int frames(long raw, int size, long lens, int n, int threshold, long out, int room) {
        long wrote = WireNative.frames(raw, size, lens, n, threshold, 6, out, room);
        if (wrote <= 0) SHADOW.fallback();
        return (int) Math.max(0, wrote);
    }

    /** A sample of batches is read back with the JDK's own zlib. */
    public static boolean check(ByteBuffer raw, ByteBuffer lens, int n, int threshold, ByteBuffer out) {
        if (!SHADOW.sample()) return true;
        String why = null;
        Inflater z = new Inflater();
        try {
            for (int i = 0, from = 0; i < n && why == null; i++) {
                int len = lens.getInt(i * 4), frame = varint(out), end = out.position() + frame, size = varint(out);
                byte[] want = new byte[len], rest = new byte[end - out.position()];
                raw.position(from);
                raw.get(want);
                out.get(rest);
                from += len;
                if (size == 0 ? len >= threshold : size != len || len < threshold) why = "packet " + i + " of " + len + " bytes says " + size;
                else if (size != 0) {
                    byte[] got = new byte[len];
                    z.reset();
                    z.setInput(rest);
                    int k = 0;
                    for (int m; k < len && (m = z.inflate(got, k, len - k)) > 0; ) k += m;
                    if (k == len && !z.finished()) z.inflate(new byte[1]);
                    if (!z.finished() || z.getRemaining() != 0) why = "packet " + i + " does not end where its frame does";
                    rest = got;
                }
                if (why == null && !Arrays.equals(want, rest)) why = "packet " + i + " of " + len + " bytes differs";
            }
            if (why == null && out.hasRemaining()) why = out.remaining() + " bytes after the last packet";
        } catch (Exception e) { why = e.toString(); } finally { z.end(); }
        SHADOW.verified();
        if (why != null) SHADOW.mismatch(why);
        return why == null;
    }

    private static int varint(ByteBuffer b) {
        for (int v = 0, s = 0; ; s += 7) { byte x = b.get(); v |= (x & 127) << s; if (x >= 0) return v; if (s > 28) throw new IllegalStateException("a length without an end"); }
    }
}
