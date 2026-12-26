// Huge pages for Java's heap and compiled code (blood-dropin/pages.blood). Only where a program may ask for them, which is Linux; nothing about the
// game changes, only how long the processor waits for memory.
package mchyper.bridge;

import java.io.*;
import java.nio.ByteBuffer;
import java.nio.charset.Charset;

public final class Pages {
    private Pages() {}

    private static final File RULE = new File("/sys/kernel/mm/transparent_hugepage/enabled");
    private static boolean on;
    private static long heap, had = -1, said = -1;
    /** The heap, and the megabytes asked for in all, when things were last moved together. */
    private static long movedHeap = -1, moved = -1;
    private static byte[] bytes = new byte[1 << 16];
    private static ByteBuffer maps;

    /** Asks for what Java has so far; {@link #again} asks for what it takes later. */
    public static String start() {
        if (!NativeLib.loaded()) return "off: no Blood library";
        if (!RULE.isFile()) return "off: this system does not let a program ask";
        try {
            String rule = text(RULE);
            if (rule.contains("[never]")) return "off: switched off on this machine (" + rule + ")";
            heap = Runtime.getRuntime().maxMemory();
            on = true;
            look(0);
            return on ? "on: asked for " + said + " MB of heap and compiled code (" + rule + ")" : "off: Linux refused, or the request itself failed";
        } catch (IOException e) {
            on = false;
            return "off: " + e;
        }
    }

    /** Now and then: Java's memory grows in pieces, and a new piece has to be asked for too. */
    public static void again() throws IOException {
        if (!on) return;
        long has = Runtime.getRuntime().totalMemory();
        // Once it has stopped growing, what it had already spread over small pages is moved together, once: the heap, or later the code compiled since.
        int gather = has != had ? 0 : has != movedHeap ? 2 : said >= moved + 16 ? 1 : 0;
        had = has;
        look(gather);
        if (gather != 0) { movedHeap = has; moved = said; }
    }

    private static void look(int gather) throws IOException {
        int n = read(new File("/proc/self/maps"));
        if (maps == null || maps.capacity() < n) maps = ByteBuffer.allocateDirect(n + n / 2);
        maps.clear();
        maps.put(bytes, 0, n);
        long got = PagesNative.ask(Native.address(maps), n, heap, gather);
        if (got < 2) on = false;
        else said = got - 2;
    }

    private static String text(File f) throws IOException {
        int n = read(f);
        return new String(bytes, 0, n, Charset.forName("US-ASCII")).trim();
    }

    private static int read(File f) throws IOException {
        FileInputStream in = new FileInputStream(f);
        try {
            int n = 0;
            for (int k; (k = in.read(bytes, n, bytes.length - n)) >= 0; ) if ((n += k) == bytes.length) bytes = java.util.Arrays.copyOf(bytes, n * 2);
            return n;
        } finally {
            in.close();
        }
    }

    public static String status() { return on ? said + " MB" : "off"; }
}
