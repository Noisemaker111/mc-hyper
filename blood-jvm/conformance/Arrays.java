import java.lang.reflect.Array;
import java.lang.reflect.ParameterizedType;
import java.lang.reflect.WildcardType;
import java.util.ArrayList;
import java.util.List;

/** A reference array keeps the class it was made with through casts, copies and reflection; the JDK calls
 *  the VM answers at the call site (strings, equality, hashes, arraycopy) keep HotSpot's results. */
public class Arrays {
    public interface Nest { interface Item { Object B = "b", C = "c"; } interface Block { Object D = "d"; } }
    static final StringBuilder OUT = new StringBuilder();
    static void note(Object o) { OUT.append(o).append(' '); }
    enum Color { RED, GREEN }
    static class Wild extends java.util.HashMap<List<? extends Number>, List<? super Integer>> {}

    static void kinds(Object o) {
        note(o.getClass().getName() + ":" + (o instanceof Object[]) + (o instanceof String[]) + (o instanceof CharSequence[])
            + (o instanceof Number[]) + (o instanceof Runnable[]) + (o instanceof Object[][]) + (o instanceof int[][]));
    }

    static final class Same {
        final int v;
        Same(int v) { this.v = v; }
        @Override public boolean equals(Object o) { return o instanceof Same s && s.v == v; }
        @Override public int hashCode() { return 100 + v; }
        int base() { return super.hashCode(); }
        boolean same(Object o) { return super.equals(o); }
    }

    static String thrown(Runnable r) {
        try { r.run(); return "ok"; } catch (RuntimeException e) { return e.getClass().getSimpleName(); }
    }

    // Each line is one call site, run for every operand pair, so a site meets receivers it was not bound for.
    static void pair(Object a, Object b) {
        note(java.util.Objects.equals(a, b) + "/" + (a != null && a.equals(b)));
        if (a != null) note(a.hashCode() == System.identityHashCode(a) ? "identity" : String.valueOf(a.hashCode()));
    }

    static void text(CharSequence cs, String s, String t) {
        note(cs.length() + ":" + s.length() + ":" + s.isEmpty() + ":" + s.hashCode() + ":" + s.equals(t));
        if (!s.isEmpty()) note((int) cs.charAt(cs.length() - 1) + "," + (int) s.charAt(0));
        note(s.indexOf('b') + "," + s.indexOf(0xe9) + "," + s.indexOf(0x1F600) + "," + s.indexOf('b', 2) + "," + s.indexOf('b', -3) + "," + s.indexOf('b', 99) + "," + s.lastIndexOf('b') + "," + s.indexOf(-1) + "," + s.indexOf(0xde00));
        note(s.startsWith(t) + "," + s.endsWith(t) + "," + Integer.signum(s.compareTo(t)) + "," + s.compareTo(t));
        if (s.length() > 2) note(s.substring(1, s.length() - 1) + "|" + (s.substring(0, s.length()) == s) + "|" + s.substring(2, 2).length());
        note(thrown(() -> s.charAt(-1)) + thrown(() -> s.charAt(s.length())) + thrown(() -> s.substring(2, 1)));
        note(new StringBuilder("<").append(s).append('>').toString());
        note(java.util.Arrays.toString(s.getBytes(java.nio.charset.StandardCharsets.UTF_8)));
        note(String.valueOf((Object) s) == s);
    }

    static final class Cell { int i; long l; double d; Object o; }

    // Loops long enough to be compiled: every element type, bad indexes and nulls mid-loop, more references than
    // the compiled code's table holds, and collections while it runs.
    static void hotLoops() {
        boolean[] z = new boolean[64]; byte[] b = new byte[64]; char[] c = new char[64]; short[] h = new short[64];
        int[] n = new int[64]; long[] j = new long[64]; float[] f = new float[64]; double[] d = new double[64];
        String[] r = new String[64]; Object[] out = new Object[64];
        long sum = 0;
        for (int k = 0; k < 20000; k++) {
            int x = k % 64, v = k * 40503 - 77777;
            z[x] = (v & 4) != 0; b[x] = (byte) v; c[x] = (char) v; h[x] = (short) v; n[x] = v; j[x] = v * 100003L;
            f[x] = v / 7f; d[x] = v / 9d; r[x] = (k & 1) == 0 ? "a" : null; out[x] = r[x];
            sum += (z[x] ? 1 : 0) + b[x] + c[x] + h[x] + n[x] + j[x] + (long) f[x] + (long) d[x] + (out[x] == null ? 1 : 2)
                + z.length + j.length + out.length;
        }
        note(sum);
        note(thrown(() -> walk(n, 65)) + thrown(() -> walk(n, -1)) + thrown(() -> walk(null, 1)));
        Cell[] cells = new Cell[6000];
        for (int k = 0; k < cells.length; k++) cells[k] = new Cell();
        long fields = 0;
        for (int k = 0; k < 60000; k++) {
            Cell e = cells[(k * 4099) % cells.length], g = cells[(k * 4099 + 4096) % cells.length];
            e.i += k; e.l += e.i; e.d += 0.5; e.o = g;
            g.i ^= e.i; fields += e.i + e.l + (long) e.d + ((Cell) e.o).i;
            if ((k & 1023) == 0) { int[] fresh = new int[2048]; fresh[k % 2048] = k; fields += fresh[k % 2048] + fresh.length; }
        }
        note(fields);
        note(thrown(() -> poke(null, 3)) + thrown(() -> poke(cells[0], 3)));
        // Type tests of more classes than one compiled site holds, beside null, strings, boxes and arrays.
        Object[] mixed = {new Cell(), new T0(), new T1(), new T2(), new T3(), new T4(), new T5(), new T6(), new T7(), new T8(), new T9(), null, "s", 7, new int[1], new String[1]};
        long types = 0;
        for (int k = 0; k < 40000; k++) types = types * 31 + kind(mixed[k % mixed.length]) + kind(mixed[(k / 64) % mixed.length]);
        note(types);
        // Math methods compiled code runs in place, over signs, extremes, NaN and -0.0.
        long[] edges = {0, 1, -1, 77, -90210, Integer.MIN_VALUE, Integer.MAX_VALUE, Long.MIN_VALUE, Long.MAX_VALUE};
        double[] reals = {0.0, -0.0, 2.5, -2.5, 1e300, Double.NaN, Double.POSITIVE_INFINITY, Double.NEGATIVE_INFINITY, Double.MIN_VALUE};
        long math = 0;
        for (int k = 0; k < 40000; k++) {
            long x = edges[k % edges.length], y = edges[(k / 9) % edges.length];
            int xi = (int) x, yi = (int) y;
            double real = reals[k % reals.length];
            math = math * 31 + Math.max(x, y) + 3 * Math.min(x, y) + 5L * Math.max(xi, yi) + 7L * Math.min(xi, yi) + 11 * Math.abs(x) + 13L * Math.abs(xi)
                + Double.doubleToRawLongBits(Math.abs(real)) + Float.floatToRawIntBits(Math.abs((float) real))
                + Double.doubleToRawLongBits(Math.sqrt(real)) + StrictMath.max(x, -y);
        }
        note(math);
        note(mix());
        note(registers());
        note(thrown(() -> cast(mixed, 3000)) + thrown(() -> cast(new Object[] {new T1(), null}, 3000)));
    }

    // Arithmetic straight from two locals, or one and the stack, for every type it is done for.
    static long mix() {
        long out = 0;
        int i = 7, j = -3; long x = 1L << 40, y = -99999999999L; float p = 1.5f, q = -0.0f; double u = 1e-3, v = 3e300;
        for (int k = 0; k < 30000; k++) {
            int a = i + j, b = i - j, c = i * j, d = i & j, e = i | j, f = i ^ j;
            long g = x + y, h = x - y, m = x * y, n = x & y, o = x | y, r = x ^ y;
            float s = p + q, t = p - q, w = p * q; double z = u + v, za = u - v, zb = u * v;
            out = out * 31 + a + b + c + d + e + f + g + h + m + n + o + r + Float.floatToRawIntBits(s) + Float.floatToRawIntBits(t)
                + Float.floatToRawIntBits(w) + Double.doubleToRawLongBits(z) + Double.doubleToRawLongBits(za) + Double.doubleToRawLongBits(zb)
                + (i + k) * (j - k) + (x + k) + (long) ((p + k) * (u - k));
            i += a ^ k; j -= c; x += g | 1; y ^= m; p = w + k; q = s; u = za + k; v = zb * u;
        }
        return out;
    }

    // What the register compiler does on its own: compares of NaN and -0.0 fused into branches, the stack
    // shuffles of longs and doubles, saturating casts, division edges, narrowing, and a slot reused by two types.
    static long registers() {
        double[] reals = {0.0, -0.0, 2.5, -2.5, 1e300, -1e300, Double.NaN, Double.POSITIVE_INFINITY, Double.NEGATIVE_INFINITY, 3e9, -3e9};
        int[] ints = {0, 1, -1, 7, -7, Integer.MIN_VALUE, Integer.MAX_VALUE, 40503};
        long[] longs = new long[8]; double[] ds = new double[8]; int[] is = new int[8];
        Cell cell = new Cell();
        long out = 0;
        for (int k = 0; k < 30000; k++) {
            double a = reals[k % reals.length], b = reals[(k / 11) % reals.length];
            float fa = (float) a, fb = (float) b;
            int bits = (a < b ? 1 : 0) | (a <= b ? 2 : 0) | (a > b ? 4 : 0) | (a >= b ? 8 : 0) | (a == b ? 16 : 0) | (a != b ? 32 : 0)
                | (fa < fb ? 64 : 0) | (fa <= fb ? 128 : 0) | (fa > fb ? 256 : 0) | (fa >= fb ? 512 : 0) | (fa == fb ? 1024 : 0) | (fa != fb ? 2048 : 0);
            long la = (long) a, lb = (long) (b * 3);
            bits |= (la < lb ? 4096 : 0) | (la == lb ? 8192 : 0) | (Long.compare(la, lb) + 1) << 14;
            int x = ints[k % ints.length], y = ints[(k / 8) % ints.length];
            int q = y == 0 ? 0 : x / y, r = y == 0 ? 0 : x % y;
            long lq = y == 0 ? 0 : (long) x * 3 / y, lr = y == 0 ? 0 : ((long) x << 33) % y;
            out = out * 31 + bits + (int) a + (long) a + (int) fa + (long) fa + q + r + lq + lr + (byte) x + (char) x + (short) x
                + (x << y) + (x >> y) + (x >>> y) + ((long) x << y) + ((long) x >> y) + ((long) x >>> y) + Double.doubleToRawLongBits(-a) + Float.floatToRawIntBits(-fa);
            int at = k & 7;
            long kept = longs[at] += la;
            double dk = ds[at] = a * 0.5;
            int ik = is[at] = x;
            long cl = cell.l = kept ^ k;
            double cd = cell.d += 1;
            out += kept + (long) dk + ik + cl + (long) cd;
            if ((k & 1) == 0) { long slot = k * 3L; out += slot; } else { double slot = k * 0.25; out += (long) slot; }
        }
        return out;
    }

    interface Odd {}
    static class T0 {} static final class T1 extends T0 implements Odd {} static final class T2 extends T0 {}
    static final class T3 extends T0 implements Odd {} static final class T4 {} static final class T5 implements Odd {}
    static final class T6 extends T0 {} static final class T7 {} static final class T8 implements Odd {} static final class T9 {}

    static int kind(Object o) {
        return (o instanceof T0 ? 1 : 0) + (o instanceof Odd ? 2 : 0) + (o instanceof Cell ? 4 : 0) + (o instanceof String ? 8 : 0)
            + (o instanceof Object ? 16 : 0) + (o instanceof int[] ? 32 : 0);
    }

    static void cast(Object[] all, int times) {
        for (int k = 0; k < times; k++) { T0 t = (T0) all[k % 2 == 0 || k < 2000 ? 1 % all.length : k % all.length]; if (t != null) t.hashCode(); }
    }

    static int walk(int[] a, int end) {
        int s = 0;
        for (int k = end < 0 ? end : 0; k < Math.max(end, 1); k++) s += a[k];
        return s;
    }

    static void poke(Cell e, int times) {
        for (int k = 0; k < times; k++) { e.i++; }
    }

    static void leaves() {
        String[] texts = {"", "abcabc", "ab", "\u00e9b\u00e9", "x\uD83D\uDE00b", "abc"};
        for (int round = 0; round < 2; round++) {
            for (String s : texts) for (String t : new String[] {"abcabc", "c", "\u00e9", ""}) text(s, s, t);
            text(new StringBuilder("abc"), "abc", "abc");
        }
        Object plain = new Object();
        Object[] values = {plain, new Object(), new Same(1), new Same(1), new Same(2), "s", new String("s"), 5, 5L, 'c', null, new int[0]};
        for (int round = 0; round < 2; round++) {
            for (Object a : values) for (Object b : values) pair(a, b);
        }
        Same same = new Same(7);
        note((same.base() == System.identityHashCode(same)) + "," + same.hashCode() + "," + same.same(new Same(7)) + "," + same.same(same));
        note(java.util.Objects.requireNonNull(plain) == plain);
        note(thrown(() -> java.util.Objects.requireNonNull(null)) + thrown(() -> ((Object) null).hashCode()) + thrown(() -> ((String) null).length()));
        for (int round = 0; round < 2; round++) {
            byte[] bytes = {1, -2, 3, -128, 127};
            note(java.util.Arrays.hashCode(bytes) + "," + java.util.Arrays.hashCode((byte[]) null) + "," + java.util.Arrays.hashCode(new byte[0]));
            byte[] up = bytes.clone(), down = bytes.clone(), out = new byte[5];
            System.arraycopy(up, 0, up, 1, 4);
            System.arraycopy(down, 1, down, 0, 4);
            System.arraycopy(bytes, 1, out, 2, 3);
            note(java.util.Arrays.toString(up) + java.util.Arrays.toString(down) + java.util.Arrays.toString(out));
            int[] ints = {1, 2, 3}; char[] chars = {'a', 'b'}; long[] longs = {4, 5}; Object[] refs = {"a", "b", "c"};
            System.arraycopy(ints, 0, ints, 1, 2);
            System.arraycopy(chars, 0, chars, 1, 1);
            System.arraycopy(longs, 1, longs, 0, 1);
            System.arraycopy(refs, 0, refs, 1, 2);
            note("" + ints[0] + ints[1] + ints[2] + chars[0] + chars[1] + longs[0] + longs[1] + refs[0] + refs[1] + refs[2]);
            note(thrown(() -> System.arraycopy(ints, 2, ints, 0, 2)) + thrown(() -> System.arraycopy(ints, 0, chars, 0, 1)) + thrown(() -> System.arraycopy(null, 0, ints, 0, 0)) + thrown(() -> System.arraycopy(ints, -1, ints, 0, 0)));
            note(Math.floorMod(-7, 3) + "," + Math.floorMod(7, -3) + "," + Math.floorMod(Integer.MIN_VALUE, -1) + "," + thrown(() -> Math.floorMod(1, 0)));
            note(Math.min(-1, 1) + "," + Math.max(-1, 1) + "," + Byte.toUnsignedInt((byte) -1) + "," + Integer.rotateLeft(0x80000001, 33));
            Integer small = Integer.valueOf(round + 100), big = Integer.valueOf(round + 1000);
            note((small == Integer.valueOf(round + 100)) + "," + small.intValue() + "," + big.intValue());
            note(Thread.currentThread() == Thread.currentThread());
        }
    }

    // Every test below is one instruction that sees all these receivers, twice: what it remembers for one
    // must not answer another.
    static void tests(Object o) {
        note((o instanceof String) + "," + (o instanceof Integer) + "," + (o instanceof Long) + "," + (o instanceof Number)
            + "," + (o instanceof Same) + "," + (o instanceof CharSequence) + "," + (o instanceof Object[]) + "," + (o instanceof String[])
            + "," + (o instanceof int[]) + "," + (o instanceof Comparable<?>));
        note(thrown(() -> { String x = (String) o; }) + thrown(() -> { Number x = (Number) o; }) + thrown(() -> { Same x = (Same) o; })
            + thrown(() -> { Object[] x = (Object[]) o; }) + thrown(() -> { String[] x = (String[]) o; }));
        note("lit" == "lit");
        note(Same.class == Same.class);
    }

    static void typeSites() {
        Object[] values = {null, "s", 5, 5L, 2.5, 'c', new Same(1), new Object(), new String[1], new Integer[1], new Object[1], new int[1], new StringBuilder("b")};
        for (int round = 0; round < 2; round++) {
            for (Object o : values) tests(o);
            for (int i = values.length - 1; i >= 0; i--) tests(values[i]);
        }
    }

    static final class Holder { static Class<?> getClass(int i) { return int.class; } }

    static void queries() {
        Object[] things = { "s", 1, 2L, new int[1], new String[1], Color.RED, new Same(1), int.class, new Object() };
        Class<?>[] types = { int.class, void.class, int[].class, String[][].class, Runnable.class, java.util.Map.Entry.class, String.class, Color.class };
        java.util.concurrent.ConcurrentHashMap<String, Integer> map = new java.util.concurrent.ConcurrentHashMap<>();
        java.util.concurrent.atomic.AtomicInteger count = new java.util.concurrent.atomic.AtomicInteger();
        java.util.concurrent.atomic.AtomicLong wide = new java.util.concurrent.atomic.AtomicLong(1L << 40);
        java.util.concurrent.atomic.AtomicReference<Object> ref = new java.util.concurrent.atomic.AtomicReference<>();
        java.util.concurrent.ConcurrentLinkedQueue<String> queue = new java.util.concurrent.ConcurrentLinkedQueue<>();
        for (int round = 0; round < 3; round++) {
            for (Object o : things) note(o.getClass().getSimpleName());
            for (Class<?> c : types) note("" + (c.isPrimitive() ? 'p' : '-') + (c.isArray() ? 'a' : '-') + (c.isInterface() ? 'i' : '-'));
            for (int i = 0; i < 40; i++) { map.merge("k" + (i % 7), 1, Integer::sum); count.incrementAndGet(); }
            note(map.get("k3") + "/" + map.size() + "/" + map.get("absent") + "/" + count.get());
            note(count.compareAndSet(0, 5) + " " + count.compareAndSet(count.get(), 5) + " " + count.get());
            note(wide.compareAndSet(1L, 2L) + " " + wide.compareAndSet(wide.get(), wide.get() + 1) + " " + wide.get());
            Object first = new Object();
            note(ref.compareAndSet(first, "no") + " " + ref.compareAndSet(ref.get(), first) + " " + (ref.get() == first));
            queue.add("q" + round);
            note(queue.size() + " " + queue.peek());
            queue.poll();
            java.lang.ref.WeakReference<Object> weak = new java.lang.ref.WeakReference<>(first);
            note(weak.refersTo(first) + " " + weak.refersTo(null) + " " + weak.refersTo(ref));
        }
        note(Holder.getClass(1).getName());
    }

    static void compares() {
        byte[] a = new byte[40], b = new byte[40], shorter = new byte[39];
        for (int i = 0; i < 40; i++) a[i] = b[i] = (byte) (i * 37);
        char[] c = "abcdefghij\u1234".toCharArray();
        int[] n = { 1, -2, Integer.MAX_VALUE, 4 };
        for (int round = 0; round < 3; round++) {
            note(java.util.Arrays.equals(a, b) + " " + java.util.Arrays.equals(a, a) + " " + java.util.Arrays.equals(a, shorter) + " " + java.util.Arrays.equals(a, null) + " " + java.util.Arrays.equals((byte[]) null, null));
            note(java.util.Arrays.equals(c, c.clone()) + " " + java.util.Arrays.equals(n, n.clone()) + " " + java.util.Arrays.equals(n, new int[] { 1, -2, 3, 4 }) + " " + java.util.Arrays.equals(c, new char[0]));
            note(java.util.Arrays.equals(a, 0, 40, b, 0, 40) + " " + java.util.Arrays.equals(a, 1, 9, b, 1, 9) + " " + java.util.Arrays.equals(a, 0, 8, b, 8, 16) + " " + java.util.Arrays.equals(a, 0, 8, b, 0, 9) + " " + java.util.Arrays.equals(a, 3, 3, b, 7, 7));
            note(java.util.Arrays.mismatch(a, b) + " " + java.util.Arrays.mismatch(a, shorter) + " " + java.util.Arrays.mismatch(a, 2, 20, b, 3, 20));
            note(java.util.Arrays.hashCode(a) + " " + java.util.Arrays.hashCode(c) + " " + java.util.Arrays.hashCode(n) + " " + java.util.Arrays.hashCode(new byte[0]) + " " + java.util.Arrays.hashCode((int[]) null));
            b[33]++;
            note(java.util.Arrays.equals(a, b) + " " + java.util.Arrays.mismatch(a, b) + " " + java.util.Arrays.equals(a, 30, 40, b, 30, 40));
            b[33]--;
        }
        note(thrown(() -> java.util.Arrays.equals(a, 0, 41, b, 0, 41)));
        note(thrown(() -> java.util.Arrays.equals(a, 5, 4, b, 0, 0)));
        note(thrown(() -> java.util.Arrays.equals(null, 0, 1, b, 0, 1)));
    }

    static String failure(Runnable r) {
        try { r.run(); return "none"; }
        catch (RuntimeException e) { return e.getClass().getSimpleName() + ":" + e.getMessage(); }
    }

    static void copies() {
        byte[] bytes = { 1, -2, 3 };
        char[] chars = { 'a', 'b' };
        String[] names = { "x", "y" };
        boolean[] flags = { true, false };
        for (int round = 0; round < 3; round++) {
            byte[] c = bytes.clone(); c[0] = 9;
            note(c.length + "" + c[0] + bytes[0] + " " + chars.clone()[1] + " " + names.clone().getClass().getSimpleName() + " " + new int[] { 4, 5 }.clone()[1] + " " + new long[] { 7L }.clone()[0] + " " + new double[] { 1.5 }.clone()[0] + " " + new short[] { 3 }.clone()[0] + " " + new float[] { 2.5f }.clone()[0] + " " + flags.clone()[0]);
            note(java.util.Arrays.toString(java.util.Arrays.copyOf(bytes, 5)) + java.util.Arrays.toString(java.util.Arrays.copyOf(bytes, 2)) + java.util.Arrays.toString(java.util.Arrays.copyOf(flags, 3)));
            note(new String(java.util.Arrays.copyOf(chars, 1)) + java.util.Arrays.copyOf(chars, 4).length);
            Object[] grown = java.util.Arrays.copyOf(names, 3);
            note(grown.getClass().getSimpleName() + java.util.Arrays.toString(grown));
            note(java.util.Objects.checkIndex(2, 3) + " " + java.util.Objects.checkFromToIndex(1, 3, 3) + " " + java.util.Objects.checkFromIndexSize(1, 2, 3));
            note(int[].class.getComponentType() + " " + String[][].class.getComponentType().getSimpleName() + " " + String.class.getComponentType() + " " + (names.getClass().getComponentType() == String.class));
            for (Class<?> kind : new Class<?>[] { int.class, long.class, byte.class, char.class, short.class, float.class, double.class, String.class, int[].class })
                note(java.lang.reflect.Array.newInstance(kind, 2).getClass().getSimpleName());
            for (int size : new int[] { 0, 1, 3, 17, 1000 }) { java.util.HashMap<Integer, Integer> m = new java.util.HashMap<>(size); for (int i = 0; i < 40; i++) m.put(i, i); note(m.size()); }
        }
        note(failure(() -> java.util.Objects.checkIndex(3, 3)));
        note(failure(() -> java.util.Objects.checkFromToIndex(2, 1, 3)));
        note(failure(() -> java.util.Objects.checkFromIndexSize(2, 2, 3)));
        note(failure(() -> java.util.Arrays.copyOf(bytes, -1)).split(":")[0]);
        note(failure(() -> java.util.Arrays.copyOf(names, -1)).split(":")[0]);
        note(failure(() -> java.util.Arrays.copyOf((byte[]) null, 1)).split(":")[0]);
        note(failure(() -> java.lang.reflect.Array.newInstance(int.class, -1)).split(":")[0]);
        try { java.util.Arrays.copyOf(chars, -2); } catch (NegativeArraySizeException e) { note("negative"); }
    }

    static class Gone {}

    /** An enum with a `name` field of its own, as Minecraft's `Rarity` has. */
    enum Tier { LOW("tier:low"), HIGH("tier:high"); final String name; Tier(String name) { this.name = name; } }

    public static void main(String[] args) throws Exception {
        typeSites();
        leaves();
        queries();
        compares();
        copies();
        hotLoops();
        hotLoops();
        kinds(new String[1]);
        kinds(new Integer[0]);
        kinds(new Object[0]);
        kinds(new String[1][2]);
        kinds(new int[1][2]);
        kinds(new ArrayList<String[]>(List.of()).toArray(new String[0][]));
        kinds(Array.newInstance(Integer.class, 1));
        kinds(args.clone());
        kinds(java.util.Arrays.copyOf(new Integer[] {1}, 3));
        kinds(List.of("a").toArray(new String[0]));
        kinds(List.of("a").stream().toArray(String[]::new));
        kinds(Color.values());
        kinds(Color.class.getEnumConstants());
        kinds(String.class.getInterfaces());
        kinds("a,b".split(","));
        Object objects = new Object[0];
        try {
            note(((String[]) objects).length);
        } catch (ClassCastException e) {
            note("cast refused");
        }
        var type = (ParameterizedType) Wild.class.getGenericSuperclass();
        for (var arg : type.getActualTypeArguments()) {
            var w = (WildcardType) ((ParameterizedType) arg).getActualTypeArguments()[0];
            note(w.getUpperBounds()[0]);
            note(w.getUpperBounds()[0]);
            note(w.getLowerBounds().length);
        }
        note(type.hashCode() == type.hashCode());
        // Several dimensions at once, as chunk and noise caches build them.
        int[][][] cube = (int[][][]) java.lang.reflect.Array.newInstance(int.class, 2, 3, 4);
        cube[1][2][3] = 7;
        note(cube.length * cube[0].length * cube[0][0].length + cube[1][2][3] + cube.getClass().getName());
        Object names = java.lang.reflect.Array.newInstance(String[].class, 2, 0);
        note(names.getClass().getName() + java.lang.reflect.Array.getLength(names));
        try { java.lang.reflect.Array.newInstance(long.class, 1, -1); } catch (NegativeArraySizeException e) { note("negative"); }
        try { java.lang.reflect.Array.newInstance(long.class, new int[0]); } catch (IllegalArgumentException e) { note("empty"); }
        // boxes made by `new` (and by reflection) answer like boxes made by `valueOf`
        @SuppressWarnings("removal")
        Object[] boxes = { new Integer(5), new Long(6), new Float(2.5f), new Double(3.5), new Boolean(true), new Character('c'), new Byte((byte) 7), new Short((short) 8) };
        for (Object box : boxes) OUT.append(box).append(box instanceof Number n ? n.doubleValue() : -1).append(box.equals(box)).append(' ');
        try { OUT.append(((Double) Double.class.getConstructor(double.class).newInstance(5.5)).doubleValue()); }
        catch (ReflectiveOperationException e) { OUT.append(e); }
        // The deprecated high-byte constructors, which LWJGL's memASCII decodes every C string with.
        byte[] ascii = {65, 66, 67, -23};
        @SuppressWarnings("deprecation")
        String all = new String(ascii, 0), part = new String(ascii, 0, 1, 3), wide = new String(ascii, 1, 0, 2);
        note(all + part + wide.length() + " " + (int) wide.charAt(0));
        // `ldc` of an absent class throws where it runs
        try { OUT.append(Gone.class); } catch (NoClassDefFoundError e) { OUT.append(" gone ").append(e.getMessage()); }
        OUT.append(' ').append(Tier.valueOf("HIGH")).append(Enum.valueOf(Tier.class, "LOW").name).append(Tier.LOW.name());
        // Member classes, as a mod that names its content after nested interfaces lists them.
        for (Class<?> c : Nest.class.getClasses()) OUT.append(' ').append(c.getSimpleName()).append(c.getFields().length);
        OUT.append(' ').append(Nest.class.getDeclaredClasses().length);
        // A blank String filled through Unsafe, as Truffle builds one.
        try {
            var f = Class.forName("sun.misc.Unsafe").getDeclaredField("theUnsafe");
            f.setAccessible(true);
            var u = (sun.misc.Unsafe) f.get(null);
            String built = (String) u.allocateInstance(String.class);
            u.putByte(built, u.objectFieldOffset(String.class.getDeclaredField("coder")), (byte) 0);
            u.putObjectVolatile(built, u.objectFieldOffset(String.class.getDeclaredField("value")), new byte[] {'h', 'i'});
            OUT.append(' ').append(built).append(built.length()).append(built.equals("hi"));
        } catch (ReflectiveOperationException e) { OUT.append(e); }
        lettered();
        throw new RuntimeException("R:" + OUT);
    }

    /** A class in no package named like a primitive descriptor (`B` for byte) stays a class. */
    static void lettered() throws Exception {
        B b = new B();
        java.util.function.Supplier<B> make = B::new;
        OUT.append(' ').append(b.n).append(B.s()).append(make.get().n).append(B.class.getName()).append(byte.class)
            .append((Object) B.class == byte.class).append(new B[] {b}.getClass().getName()).append(Class.forName("B") == B.class)
            .append(B.class.getDeclaredMethod("self", B.class).invoke(b, b) == b)
            .append(B.class.getDeclaredField("next").getType().getSimpleName());
    }
}

class B {
    int n = 3;
    B next;
    static String s() { return "s"; }
    B self(B other) { return other; }
}
