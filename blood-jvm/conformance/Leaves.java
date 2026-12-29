import java.lang.invoke.MethodHandles;
import java.lang.invoke.VarHandle;
import java.nio.ByteOrder;
import java.util.ArrayList;
import java.util.List;
import java.util.Objects;

/** What compiled code answers without a call, at the edges of each answer: text, copies, swaps, switches, bit moves, rounding, type tests. */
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

    /** More cases than one run of comparisons takes, close together and far apart. */
    static int dense(int v) {
        int r = 0;
        switch (v) {
            case 5: r += 16; break; case 6: r += 19; break; case 7: r += 22; break; case 8: r += 25; break; case 9: r += 28; break; case 10: r += 31; break; case 11: r += 34; break; case 12: r += 37; break;
            case 13: r += 40; break; case 14: r += 43; break; case 15: r += 46; break; case 16: r += 49; break; case 17: r += 52; break; case 18: r += 55; break; case 19: r += 58; break; case 20: r += 61; break;
            case 21: r += 64; break; case 22: r += 67; break; case 23: r += 70; break; case 24: r += 73; break; case 25: r += 76; break; case 26: r += 79; break; case 27: r += 82; break; case 28: r += 85; break;
            case 29: r += 88; break; case 30: r += 91; break; case 31: r += 94; break; case 32: r += 97; break; case 33: r += 100; break; case 34: r += 103; break; case 35: r += 106; break; case 36: r += 109; break;
            case 37: r += 112; break; case 38: r += 115; break; case 39: r += 118; break; case 40: r += 121; break; case 41: r += 124; break; case 42: r += 127; break; case 43: r += 130; break; case 44: r += 133; break;
            case 45: r += 136; break; case 46: r += 139; break; case 47: r += 142; break; case 48: r += 145; break; case 49: r += 148; break; case 50: r += 151; break; case 51: r += 154; break; case 52: r += 157; break;
            case 53: r += 160; break; case 54: r += 163; break; case 55: r += 166; break; case 56: r += 169; break; case 57: r += 172; break; case 58: r += 175; break; case 59: r += 178; break; case 60: r += 181; break;
            case 61: r += 184; break; case 62: r += 187; break; case 63: r += 190; break; case 64: r += 193; break; case 65: r += 196; break; case 66: r += 199; break; case 67: r += 202; break; case 68: r += 205; break;
            case 69: r += 208; break; case 70: r += 211; break; case 71: r += 214; break; case 72: r += 217; break; case 73: r += 220; break; case 74: r += 223; break; case 75: r += 226; break; case 76: r += 229; break;
            case 77: r += 232; break; case 78: r += 235; break; case 79: r += 238; break; case 80: r += 241; break; case 81: r += 244; break; case 82: r += 247; break; case 83: r += 250; break; case 84: r += 253; break;
            default: r = -1;
        }
        return r;
    }
    static int sparse(int v) {
        int r = 0;
        switch (v) {
            case -2147483648: r += 2; break; case -70000: r += 9; break; case -1: r += 16; break; case 5: r += 23; break; case 42: r += 30; break; case 153: r += 37; break; case 338: r += 44; break; case 597: r += 51; break;
            case 930: r += 58; break; case 1337: r += 65; break; case 1818: r += 72; break; case 2373: r += 79; break; case 3002: r += 86; break; case 3705: r += 93; break; case 4482: r += 100; break; case 5333: r += 107; break;
            case 6258: r += 114; break; case 7257: r += 121; break; case 8330: r += 128; break; case 9477: r += 135; break; case 10698: r += 142; break; case 11993: r += 149; break; case 13362: r += 156; break; case 14805: r += 163; break;
            case 16322: r += 170; break; case 17913: r += 177; break; case 19578: r += 184; break; case 21317: r += 191; break; case 23130: r += 198; break; case 25017: r += 205; break; case 26978: r += 212; break; case 29013: r += 219; break;
            case 31122: r += 226; break; case 33305: r += 233; break; case 35562: r += 240; break; case 37893: r += 247; break; case 40298: r += 254; break; case 42777: r += 261; break; case 45330: r += 268; break; case 47957: r += 275; break;
            case 50658: r += 282; break; case 53433: r += 289; break; case 56282: r += 296; break; case 59205: r += 303; break; case 62202: r += 310; break; case 65273: r += 317; break; case 68418: r += 324; break; case 71637: r += 331; break;
            case 74930: r += 338; break; case 78297: r += 345; break; case 81738: r += 352; break; case 85253: r += 359; break; case 88842: r += 366; break; case 92505: r += 373; break; case 96242: r += 380; break; case 100053: r += 387; break;
            case 103938: r += 394; break; case 107897: r += 401; break; case 111930: r += 408; break; case 116037: r += 415; break; case 120218: r += 422; break; case 124473: r += 429; break; case 128802: r += 436; break; case 133205: r += 443; break;
            case 137682: r += 450; break; case 142233: r += 457; break; case 146858: r += 464; break; case 151557: r += 471; break; case 156330: r += 478; break; case 161177: r += 485; break; case 166098: r += 492; break; case 171093: r += 499; break;
            case 176162: r += 506; break; case 181305: r += 513; break; case 186522: r += 520; break; case 191813: r += 527; break; case 197178: r += 534; break; case 202617: r += 541; break; case 208130: r += 548; break; case 213717: r += 555; break;
            case 219378: r += 562; break; case 225113: r += 569; break; case 230922: r += 576; break; case 2147483647: r += 583; break;
            default: r = -2;
        }
        return r;
    }
    static void switches() {
        for (int i = 0; i < 90; i++) see(dense(i));
        for (int i = -3; i < 84; i++) { see(sparse(i)); see(sparse(i * i * 37 + 5)); see(sparse(i * i * 37 + 6)); }
        for (int v : new int[] {Integer.MIN_VALUE, Integer.MAX_VALUE, -70000, -69999, Integer.MIN_VALUE + 1}) { see(sparse(v)); see(dense(v)); }
    }

    static void edges() {
        String[] all = {"", "a", "ab", "abc", "b", "bc", "c", "abcabc", "é", "abé", "éa", "中", "a\u0000", "\u007f"};
        for (String a : all) {
            for (String b : all) {
                see(a.startsWith(b) ? 1 : 0); see(a.endsWith(b) ? 1 : 0); see((a + b).startsWith(b) ? 1 : 0); see((a + b).endsWith(b) ? 1 : 0);
            }
            for (int c : new int[] {'a', 'b', 'c', 0, 127, 128, 'é', '中', -1, 0x1f600, 256 + 'a', Integer.MIN_VALUE, Integer.MAX_VALUE}) {
                see(a.indexOf(c));
                for (int from = -2; from < 8; from++) see(a.indexOf(c, from));
                see(a.indexOf(c, Integer.MIN_VALUE)); see(a.indexOf(c, Integer.MAX_VALUE));
            }
            try { see(a.startsWith(null) ? 1 : 0); } catch (NullPointerException e) { see(-2); }
            try { see(a.endsWith(null) ? 1 : 0); } catch (NullPointerException e) { see(-2); }
        }
    }

    static void copy(Object from, int a, Object to, int b, int n) {
        try { System.arraycopy(from, a, to, b, n); see(1); }
        catch (IndexOutOfBoundsException e) { see(-1); } catch (ArrayStoreException e) { see(e.getMessage()); } catch (NullPointerException e) { see(-3); }
        for (Object o : new Object[] {from, to}) if (o != null && o.getClass().isArray()) for (int i = 0; i < java.lang.reflect.Array.getLength(o); i++) see(java.lang.reflect.Array.get(o, i));
    }
    static Object filled(int kind, int n) {
        Object o = switch (kind) {
            case 0 -> new byte[n]; case 1 -> new char[n]; case 2 -> new short[n]; case 3 -> new int[n]; case 4 -> new long[n];
            case 5 -> new float[n]; case 6 -> new double[n]; case 7 -> new String[n]; case 8 -> new Object[n]; default -> new Integer[n];
        };
        for (int i = 0; i < n; i++) switch (kind) {
            case 0 -> ((byte[]) o)[i] = (byte) (i * 29); case 1 -> ((char[]) o)[i] = (char) (i * 79); case 2 -> ((short[]) o)[i] = (short) (i * 777);
            case 3 -> ((int[]) o)[i] = i * 1234567; case 4 -> ((long[]) o)[i] = i * 123456789012L; case 5 -> ((float[]) o)[i] = i / 3f;
            case 6 -> ((double[]) o)[i] = i / 7d; case 7 -> ((String[]) o)[i] = "s" + i; case 8 -> ((Object[]) o)[i] = i % 2 == 0 ? "o" + i : (Object) i;
            default -> ((Integer[]) o)[i] = i + 1000;
        }
        return o;
    }
    static void copies() {
        for (int kind = 0; kind < 10; kind++) {
            for (int[] r : new int[][] {{0, 0, 9}, {1, 3, 4}, {3, 1, 4}, {0, 9, 0}, {9, 0, 0}, {0, 5, 5}, {5, 0, 5}, {-1, 0, 2}, {0, -1, 2}, {0, 0, -1}, {8, 0, 2}, {0, 8, 2}, {Integer.MAX_VALUE, 0, 1}, {0, Integer.MAX_VALUE, 1}, {1, 1, Integer.MAX_VALUE}, {2, 2, 3}}) {
                Object one = filled(kind, 9);
                copy(one, r[0], one, r[1], r[2]);
                copy(filled(kind, 9), r[0], filled(kind, 9), r[1], r[2]);
            }
            Object far = filled(kind, 700);
            copy(far, 0, far, 1, 699); copy(far, 1, far, 0, 699); copy(far, 0, far, 350, 350);
            for (int other = 0; other < 10; other++) copy(filled(kind, 4), 0, filled(other, 4), 1, 3);
            copy(null, 0, filled(kind, 2), 0, 1); copy(filled(kind, 2), 0, null, 0, 1); copy("text", 0, filled(kind, 2), 0, 1); copy(filled(kind, 2), 0, new Object(), 0, 0);
        }
    }

    static class Cells {
        volatile int i = 5; volatile long l = 1L << 40; volatile Object o = "first"; static volatile int s = 3;
        static final VarHandle I, L, O, S, A;
        static {
            try {
                var k = MethodHandles.lookup();
                I = k.findVarHandle(Cells.class, "i", int.class); L = k.findVarHandle(Cells.class, "l", long.class); O = k.findVarHandle(Cells.class, "o", Object.class);
                S = k.findStaticVarHandle(Cells.class, "s", int.class); A = MethodHandles.arrayElementVarHandle(Object[].class);
            } catch (ReflectiveOperationException e) { throw new Error(e); }
        }
    }
    static void swaps() {
        Cells c = new Cells(); Object[] a = {"x", null, 3};
        for (int i = 0; i < 6; i++) {
            see(Cells.I.compareAndSet(c, 5, -i) ? 1 : 0); see(c.i); see(Cells.I.compareAndSet(c, -i, 5) ? 1 : 0); see(c.i);
            see(Cells.L.compareAndSet(c, 1L << 40, -1L - i) ? 1 : 0); see(Cells.L.compareAndSet(c, 0L, 9L) ? 1 : 0); see(c.l); see(Cells.L.compareAndSet(c, -1L - i, 1L << 40) ? 1 : 0); see(c.l);
            see(Cells.O.compareAndSet(c, "first", null) ? 1 : 0); see(c.o); see(Cells.O.compareAndSet(c, null, "first") ? 1 : 0); see(Cells.O.compareAndSet(c, a, a) ? 1 : 0); see(c.o);
            see(Cells.S.compareAndSet(3, 4) ? 1 : 0); see(Cells.s); see(Cells.S.compareAndSet(4, 3) ? 1 : 0);
            see(Cells.A.compareAndSet(a, 0, "x", "y") ? 1 : 0); see(Cells.A.compareAndSet(a, 1, null, "z") ? 1 : 0); see(Cells.A.compareAndSet(a, 1, null, "w") ? 1 : 0); see(a[0]); see(a[1]); see(Cells.A.compareAndSet(a, 0, "y", "x") ? 1 : 0); see(Cells.A.compareAndSet(a, 1, "z", null) ? 1 : 0);
        }
        var map = new java.util.concurrent.ConcurrentHashMap<String, Integer>(); var at = new java.util.concurrent.atomic.AtomicInteger();
        for (int i = 0; i < 300; i++) { map.merge("k" + i % 70, i, Integer::sum); at.incrementAndGet(); at.compareAndSet(i, -i); }
        long t = 0; for (var e : map.entrySet()) t += e.getKey().hashCode() * (long) e.getValue();
        see(t); see(at.get());
    }

    static Object make(int i) { return i % 3 == 0 ? "s" + i % 7 : i % 3 == 1 ? Integer.valueOf(i % 5) : Long.valueOf(i % 5); }

    @SuppressWarnings("unchecked")
    static void hosts() throws Exception {
        StringBuffer shared = new StringBuffer();
        for (int i = 0; i < 400; i++) {
            shared.append((char) (i % 90 == 89 ? 0x4e2d : 'a' + i % 26));
            if (i % 50 == 0) { see(shared.toString()); shared.setLength(i % 100); }
            see(shared.length());
        }
        StringBuffer raced = new StringBuffer();
        Thread[] ts = new Thread[4];
        for (int t = 0; t < 4; t++) { ts[t] = new Thread(() -> { for (int i = 0; i < 200; i++) { synchronized (raced) { raced.append('<'); if (i % 20 == 0) Thread.yield(); raced.append('>'); } } }); ts[t].start(); }
        for (Thread t : ts) t.join();
        see(raced.toString());
        String[] words = {"Plain", "plain", "", "ÉTÉ", "x中y", "UPPER_1", "a b"};
        for (int i = 0; i < 70; i++) {
            String w = words[i % 7], v = words[i * 3 % 7];
            see(w.toLowerCase(java.util.Locale.ROOT)); see(w.toUpperCase(java.util.Locale.ROOT)); see(w.toLowerCase(java.util.Locale.ROOT) == w ? 1 : 0);
            see(((Comparable<Object>) (Object) w).compareTo(v)); see(w.compareToIgnoreCase(v)); see(w.equalsIgnoreCase(v) ? 1 : 0);
            CharSequence c = i % 2 == 0 ? w : new StringBuilder(w);
            see(c.toString()); see(c.length() > 1 ? c.subSequence(1, c.length()).toString() : "-");
            see(w.replace('a', 'b')); see(w.concat(v)); see(w.replaceFirst("[a-z]", "#")); see(w.strip().isBlank() ? 1 : 0);
            see(new StringBuilder("<").append((CharSequence) w, 0, w.length()).append(v, 0, v.length() / 2).append('é').append((CharSequence) v, 0, v.length()));
            Object a = make(i), b = make(i + 3);
            see(Integer.signum(((Comparable<Object>) a).compareTo(b))); see(a.toString());
            see(java.util.Optional.ofNullable(i % 4 == 0 ? null : w).orElse("none")); see(Boolean.valueOf(i % 2 == 0) == Boolean.TRUE ? 1 : 0);
            try { see(Integer.parseInt(i % 5 == 0 ? w : "" + i)); } catch (NumberFormatException e) { see(e.getMessage()); }
            try { see(w.charAt(i % 9)); see(((Comparable<Object>) (Object) w).compareTo(i % 6 == 0 ? null : (Object) v)); } catch (IndexOutOfBoundsException | NullPointerException e) { see(e.getClass().getName()); }
            try { see(((Comparable<Object>) a).compareTo(make(i + 1))); } catch (ClassCastException e) { see("cast"); }
        }
        for (int n = 0; n < 3; n++) for (var m : Comparable.class.getMethods()) { see(m.getName()); see(m.getParameterCount()); see(m.getParameterTypes()[0].getName()); see(m.getDeclaringClass()); see(m.getReturnType().isPrimitive() ? 1 : 0); }
        Class<?>[] kinds = {String.class, Leaves.class, int.class, Object[].class, List.class, ArrayList.class};
        for (var k : kinds) for (var o : kinds) see(k.isAssignableFrom(o) ? 1 : 0);
        for (var k : kinds) see(k.getClassLoader() == null ? 0 : 1);
    }

    public static int counted = 41;
    public static final int FIXED = -9;
    static final int[] LATE = {0};
    static class Late { static { LATE[0]++; } public static int value = 77; }
    volatile Object slot = "first";
    byte fByte; boolean fBool; short fShort; char fChar; int fInt; long fLong;

    /** Primitive `Unsafe` reads and writes across `byte[]`, `int[]`, off-heap memory (both `(Object, long)` and `(long)`), and instance fields. */
    static void unsafePrims() throws Exception {
        var got = sun.misc.Unsafe.class.getDeclaredField("theUnsafe");
        got.setAccessible(true);
        var u = (sun.misc.Unsafe) got.get(null);
        long bOff = sun.misc.Unsafe.ARRAY_BYTE_BASE_OFFSET;
        long iOff = sun.misc.Unsafe.ARRAY_INT_BASE_OFFSET;
        byte[] buf = new byte[32];
        int[] ints = new int[8];
        long mem = u.allocateMemory(32);
        Leaves inst = new Leaves();
        long oByte = u.objectFieldOffset(Leaves.class.getDeclaredField("fByte"));
        long oBool = u.objectFieldOffset(Leaves.class.getDeclaredField("fBool"));
        long oShort = u.objectFieldOffset(Leaves.class.getDeclaredField("fShort"));
        long oChar = u.objectFieldOffset(Leaves.class.getDeclaredField("fChar"));
        long oInt = u.objectFieldOffset(Leaves.class.getDeclaredField("fInt"));
        long oLong = u.objectFieldOffset(Leaves.class.getDeclaredField("fLong"));
        try {
            for (int i = 0; i < 16; i++) {
                byte bv = (byte) (0x80 + i * 7);
                short sv = (short) (-1000 + i * 131);
                char cv = (char) (0x9000 + i * 257);
                int iv = 0x12345678 ^ (i * 0x01010101);
                long lv = 0x1122334455667788L ^ ((long) i << 40);
                // Heap byte[] unaligned & aligned reads/writes
                u.putByte(buf, bOff + i, bv);
                see(u.getByte(buf, bOff + i));
                u.putBoolean(buf, bOff + 1, (i & 1) != 0);
                see(u.getBoolean(buf, bOff + 1) ? 1 : 0);
                u.putShort(buf, bOff + 3, sv);
                see(u.getShort(buf, bOff + 3));
                u.putChar(buf, bOff + 5, cv);
                see(u.getChar(buf, bOff + 5));
                u.putInt(buf, bOff + 7, iv);
                see(u.getInt(buf, bOff + 7));
                see(u.getByte(buf, bOff + 7));
                u.putLong(buf, bOff + 11, lv);
                see((int) u.getLong(buf, bOff + 11));
                see((int) (u.getLong(buf, bOff + 11) >>> 32));
                // Heap int[] primitive array reads/writes
                u.putInt(ints, iOff + (i & 7) * 4L, iv);
                see(u.getInt(ints, iOff + (i & 7) * 4L));
                see(u.getByte(ints, iOff + (i & 7) * 4L + 1));
                // Off-heap (Object=null, long) and absolute (long) forms
                u.putByte(null, mem + i, bv);
                see(u.getByte(null, mem + i));
                see(u.getByte(mem + i));
                u.putByte(mem + 1, (byte) ~bv);
                see(u.getByte(null, mem + 1));
                u.putShort(mem + 2, sv);
                see(u.getShort(mem + 2));
                see(u.getShort(null, mem + 2));
                u.putChar(mem + 4, cv);
                see(u.getChar(mem + 4));
                u.putInt(mem + 8, iv);
                see(u.getInt(mem + 8));
                see(u.getInt(null, mem + 8));
                u.putLong(mem + 16, lv);
                see((int) u.getLong(mem + 16));
                see((int) (u.getLong(null, mem + 16) >>> 32));
                // Instance fields
                u.putByte(inst, oByte, bv); see(u.getByte(inst, oByte)); see(inst.fByte);
                u.putBoolean(inst, oBool, (i & 1) == 0); see(u.getBoolean(inst, oBool) ? 1 : 0); see(inst.fBool ? 1 : 0);
                u.putShort(inst, oShort, sv); see(u.getShort(inst, oShort)); see(inst.fShort);
                u.putChar(inst, oChar, cv); see(u.getChar(inst, oChar)); see(inst.fChar);
                u.putInt(inst, oInt, iv); see(u.getInt(inst, oInt)); see(inst.fInt);
                u.putIntVolatile(inst, oInt, iv ^ 0x55aa); see(u.getIntVolatile(inst, oInt));
                u.putLong(inst, oLong, lv); see((int) u.getLong(inst, oLong)); see((int) (inst.fLong >>> 32));
                u.putLongVolatile(inst, oLong, ~lv); see((int) u.getLongVolatile(inst, oLong));
            }
        } finally {
            u.freeMemory(mem);
        }
    }

    /** Hashes, equality and `Optional` at sites that see every kind of box, classes, text and null; reflected fields; `sun.misc.Unsafe`. */
    static void kinds() throws Exception {
        Object[] all = {true, false, 1L, -1L, 1L << 40, 7, (short) 7, (byte) 7, 'c', 1.5, 1.5f, Double.NaN, 0.0, -0.0, "seven", "s\u00e9ven", String.class, int.class, Leaves.class, List.of(1), null, true, 7, 1L, "seven", String.class};
        for (Object a : all) {
            if (a != null) see(a.getClass().getName());
            if (a != null && !(a instanceof Class)) see(a.hashCode());
            if (a instanceof Class) see(a.hashCode() == System.identityHashCode(a) ? 1 : 0);
            for (Object b : all) { see(a != null && a.equals(b) ? 1 : 0); see(Objects.equals(a, b) ? 1 : 0); }
            see(String.valueOf(a).length()); see(a instanceof String && a.toString() == a && Objects.toString(a) == a ? 1 : 0); see(a == null ? "" : a.toString());
            java.util.Optional<Object> o = java.util.Optional.ofNullable(a);
            see(o.isPresent() ? 1 : 0); see(o.isEmpty() ? 1 : 0); see(String.valueOf(o.orElse("none"))); see(o.map(x -> x.toString()).orElseGet(() -> "made"));
            see(o.filter(x -> x instanceof Number).isPresent() ? 1 : 0); see(o.toString()); see(o.equals(java.util.Optional.ofNullable(a)) ? 1 : 0); see(o.stream().count());
            see(o.flatMap(x -> java.util.Optional.of("in" + x)).or(() -> java.util.Optional.of("or")).get());
            if (!(a instanceof Class)) see(o.hashCode());
            int[] n = {0}; o.ifPresent(x -> n[0]++); o.ifPresentOrElse(x -> n[0] += 10, () -> n[0] += 100); see(n[0]);
            try { see(o.orElseThrow().toString()); } catch (java.util.NoSuchElementException e) { see(e.getMessage()); }
            try { see(o.orElseThrow(IllegalStateException::new).toString()); } catch (IllegalStateException e) { see("state"); }
        }
        see(java.util.Optional.empty() == java.util.Optional.ofNullable(null) ? 1 : 0);
        Object[] arrs = {new int[1], new long[1], new byte[1], new char[1], new short[1], new float[1], new double[1], new String[1], new Object[1], "abc", "\u00e9", 7, Leaves.class, null};
        for (int n = 0; n < 3; n++) for (Object a : arrs) {
            try { see(a.getClass().getName()); } catch (NullPointerException e) { see("npe"); }
        }
        try { java.util.Optional.of(null); } catch (NullPointerException e) { see("null"); }
        for (int i = 0; i < 5; i++) for (var f : Leaves.class.getFields()) {
            see(f.getName()); see(f.getType() == int.class ? 1 : 0);
            if (f.getType() == int.class) see(f.getInt(null));
            counted++;
        }
        for (int i = 0; i < 3; i++) see(Late.class.getField("value").getInt(null) + LATE[0]);
        try { see(Leaves.class.getDeclaredField("sum").getInt(null)); } catch (IllegalArgumentException e) { see("kind"); }
        var got = sun.misc.Unsafe.class.getDeclaredField("theUnsafe");
        got.setAccessible(true);
        var u = (sun.misc.Unsafe) got.get(null);
        long at = u.objectFieldOffset(Leaves.class.getDeclaredField("slot"));
        Leaves me = new Leaves();
        VarHandle h = MethodHandles.lookup().findVarHandle(Leaves.class, "slot", Object.class);
        VarHandle each = MethodHandles.arrayElementVarHandle(Object[].class);
        Object[] cells = new Object[4];
        for (int i = 0; i < 6; i++) {
            see(u.compareAndSwapObject(me, at, "first", "second") ? 1 : 0); see(u.getObjectVolatile(me, at));
            see(u.getAndSetObject(me, at, i % 2 == 0 ? "first" : null)); u.putOrderedObject(me, at, "first"); see(me.slot);
            h.setVolatile(me, "v" + i); see(h.getVolatile(me)); see(h.compareAndSet(me, me.slot, "first") ? 1 : 0);
            each.setVolatile(cells, i % 4, "e" + i); see(each.getVolatile(cells, i % 4)); see(each.getVolatile(cells, 3));
            try { each.getVolatile(cells, 4); } catch (IndexOutOfBoundsException e) { see("bounds"); }
            long[] longs = new long[5]; java.util.Arrays.fill(longs, i); java.util.Arrays.fill(longs, 1, 3, 9L); see(java.util.Arrays.hashCode(longs));
            Object[] refs = new String[3]; java.util.Arrays.fill(refs, "x" + i); see(refs[2]);
        }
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
            switches(); out.append(sum).append(' ');
            edges(); out.append(sum).append(' ');
            copies(); out.append(sum).append(' ');
            swaps(); out.append(sum).append(' ');
            hosts(); out.append(sum).append(' ');
            threads(); out.append(sum).append(' ');
            unsafePrims(); out.append(sum).append(' ');
            kinds(); out.append(sum).append('|');
        }
        throw new RuntimeException(out.toString());
    }
}
