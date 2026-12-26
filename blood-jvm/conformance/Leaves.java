import java.lang.invoke.MethodHandles;
import java.lang.invoke.VarHandle;
import java.nio.ByteOrder;
import java.util.ArrayList;
import java.util.List;
import java.util.Objects;

/** What compiled code answers without a call, at the edges of each answer: text, bit moves, rounding, type tests. */
public class Leaves {
    static long sum = 7;
    static void see(long v) { sum = sum * 31 + v; }
    static void see(Object v) { see(String.valueOf(v).hashCode()); }

    static String text(int n, int odd, char with) {
        StringBuilder b = new StringBuilder();
        for (int i = 0; i < n; i++) b.append(i == odd ? with : (char) ('a' + i % 26));
        return b.toString();
    }

    static void equal() {
        for (int n = 0; n < 20; n++) {
            String a = text(n, -1, 'x');
            see(a.equals(text(n, -1, 'x')) ? 1 : 0);
            see(a.equals(null) ? 1 : 0);
            see(a.equals((Object) n) ? 1 : 0);
            see(a.equals(new StringBuilder(a)) ? 1 : 0);
            see(a.equals(new byte[n]) ? 1 : 0);
            see(((Object) a).equals(a + "z") ? 1 : 0);
            for (int i = 0; i < n; i++) {
                see(a.equals(text(n, i, 'X')) ? 1 : 0);
                see(a.equals(text(n, i, 'é')) ? 1 : 0);
                see(text(n, i, '中').equals(text(n, i, '中')) ? 1 : 0);
                see(text(n, i, '中').equals(a) ? 1 : 0);
            }
        }
        Object[] mixed = {"one", 1, 2L, 'c', null, new int[0], List.of("one"), "one".substring(0, 3)};
        for (Object a : mixed) for (Object b : mixed) see(a != null && a.equals(b) ? 1 : 0);
    }

    // Half of a surrogate pair alone is not here: the VM keeps text as UTF-8, which has no such character.
    static void points() {
        String[] all = {"", "plain", "été", "😀x"};
        for (String s : all) for (int i = -1; i <= s.length(); i++) {
            try { see(s.codePointAt(i)); } catch (IndexOutOfBoundsException e) { see(-9); }
            try { see(s.charAt(i)); } catch (IndexOutOfBoundsException e) { see(-8); }
        }
    }

    static void build() {
        StringBuilder b = new StringBuilder(1);
        for (int i = 0; i < 40; i++) {
            b.append("ab").append("").insert(i, "q").append(i % 7 == 3 ? "ü" : "-").append(i == 30 ? "中" : "=");
            see(b.toString());
        }
        char[] c = "constructed".toCharArray();
        see(new String(c)); see(new String(c, 2, 5)); see(new String("copy")); see(new String(new StringBuffer("buffer")));
        try { see(new String(c, 5, 50)); } catch (IndexOutOfBoundsException e) { see(-7); }
        try { see(new String((char[]) null)); } catch (NullPointerException e) { see(-6); }
        try { see(new String((String) null)); } catch (NullPointerException e) { see(-5); }
        see(new String("same") == new String("same") ? 1 : 0);
        see(new String("kept").intern() == "kept" ? 1 : 0);
    }

    static void numbers() {
        double[] ds = {0.0, -0.0, 0.5, -0.5, 1.5, 2.5, -2.5, 1e300, -1e300, 4503599627370495.5, Double.MIN_VALUE, Double.NaN, Double.POSITIVE_INFINITY, Double.NEGATIVE_INFINITY};
        for (double a : ds) {
            see(Double.doubleToRawLongBits(a)); see(Double.doubleToLongBits(a));
            see(Double.doubleToRawLongBits(Double.longBitsToDouble(Double.doubleToRawLongBits(a) ^ 1)));
            see(Double.doubleToLongBits(Math.ceil(a))); see(Double.doubleToLongBits(Math.floor(a))); see(Double.doubleToLongBits(Math.rint(a)));
            see(Double.isNaN(a) ? 1 : 0); see(Float.isNaN((float) a) ? 1 : 0);
            see(Float.floatToRawIntBits((float) a)); see(Float.floatToIntBits(Float.intBitsToFloat(Float.floatToRawIntBits((float) a) ^ 3)));
            for (double b : ds) {
                see(Double.doubleToLongBits(Math.max(a, b))); see(Double.doubleToLongBits(Math.min(a, b))); see(Double.compare(a, b));
                see(Float.floatToIntBits(Math.max((float) a, (float) b))); see(Float.floatToIntBits(Math.min((float) a, (float) b))); see(Float.compare((float) a, (float) b));
            }
        }
        long[] ls = {0, 1, -1, 42, 0x0102030405060708L, Long.MIN_VALUE, Long.MAX_VALUE, 0xffffffffL};
        for (long a : ls) {
            int i = (int) a;
            see(Long.reverseBytes(a)); see(Integer.reverseBytes(i)); see(Integer.toUnsignedLong(i)); see(Integer.highestOneBit(i)); see(Long.signum(a));
            for (long b : ls) {
                see(Long.compare(a, b)); see(Integer.compare(i, (int) b)); see(Long.rotateLeft(a, (int) b)); see(Integer.rotateRight(i, (int) b));
                try { see(Math.floorDiv(a, b)); see(Math.floorMod(a, b)); see(Math.floorMod(i, (int) b)); } catch (ArithmeticException e) { see(-4); }
            }
        }
    }

    static int kind(Object o) {
        int k = 0;
        if (o instanceof byte[]) k |= 1;
        if (o instanceof int[]) k |= 2;
        if (o instanceof long[]) k |= 4;
        if (o instanceof char[]) k |= 8;
        if (o instanceof double[]) k |= 16;
        if (o instanceof float[]) k |= 32;
        if (o instanceof short[]) k |= 64;
        if (o instanceof Object[]) k |= 128;
        if (o instanceof Comparable) k |= 256;
        if (o instanceof Cloneable) k |= 512;
        return k;
    }
    static byte[] bytes(Object o) { return (byte[]) o; }

    static void types() {
        List<Object> all = new ArrayList<>(List.of(new byte[1], new int[1], new long[1], new char[1], new double[1], new float[1], new short[1], new String[1], new int[1][1],
            1, 2L, 3f, 4d, 'c', (short) 5, (byte) 6, true, "s", new StringBuilder("b"), Thread.State.NEW, new ArrayList<>(), new Object(), Integer.class, new java.util.HashMap<>()));
        for (int round = 0; round < 3; round++) for (Object o : all) {
            see(kind(o));
            try { see(bytes(o).length); } catch (ClassCastException e) { see(-3); }
        }
        for (Object o : new Object[] {Integer.class, String.class.getMethods()[0], String.class.getConstructors()[0]})
            see((o instanceof java.lang.reflect.AnnotatedElement ? 1 : 0) + (o instanceof java.lang.reflect.Type ? 2 : 0) + (o instanceof java.lang.reflect.Executable ? 4 : 0) + (o instanceof java.io.Serializable ? 8 : 0));
        see(int.class == Integer.TYPE ? 1 : 0); see(void.class == Void.TYPE ? 1 : 0); see(Double.TYPE);
    }

    static void checks() {
        for (int i = -2; i < 5; i++) {
            try { see(Objects.checkIndex(i, 3)); } catch (IndexOutOfBoundsException e) { see(e.getMessage()); }
            try { see(Objects.checkFromToIndex(i, 3, 4)); } catch (IndexOutOfBoundsException e) { see(e.getMessage()); }
            try { see(Objects.checkFromIndexSize(i, 2, 4)); } catch (IndexOutOfBoundsException e) { see(e.getMessage()); }
            see(new java.util.HashMap<Integer, Integer>(Math.max(i, 0)).size());
        }
        VarHandle big = MethodHandles.byteArrayViewVarHandle(long[].class, ByteOrder.BIG_ENDIAN), little = MethodHandles.byteArrayViewVarHandle(int[].class, ByteOrder.LITTLE_ENDIAN);
        byte[] raw = new byte[19];
        for (int i = 0; i < raw.length; i++) raw[i] = (byte) (i * 37);
        for (int i = 0; i < 11; i++) { see((long) big.get(raw, i)); see((int) little.get(raw, i)); }
    }

    static void threads() throws Exception {
        String[] names = new String[4];
        Thread[] ts = new Thread[4];
        for (int i = 0; i < 4; i++) {
            int me = i;
            ts[i] = new Thread(() -> {
                for (int n = 0; n < 50; n++) { if (n % 10 == 0) Thread.yield(); names[me] = Thread.currentThread().getName(); }
            }, "worker" + i);
            ts[i].start();
        }
        for (Thread t : ts) t.join();
        for (String n : names) see(n);
        see(Thread.currentThread().getName());
    }

    public static void main(String[] args) throws Exception {
        StringBuilder out = new StringBuilder("R:");
        for (int i = 0; i < 3; i++) {
            equal(); out.append(sum).append(' ');
            points(); out.append(sum).append(' ');
            build(); out.append(sum).append(' ');
            numbers(); out.append(sum).append(' ');
            types(); out.append(sum).append(' ');
            checks(); out.append(sum).append(' ');
            threads(); out.append(sum).append('|');
        }
        throw new RuntimeException(out.toString());
    }
}
