/**
 * `super.m()` through an interface default and `x.m()` share one constant: each keeps its own target. Then class names
 * as reflection reports them: member, local, anonymous, lambda, arrays and a `$` in a top-level name.
 */
public class Dispatch {
    interface User { default void visit(StringBuilder b) { b.append('d'); } }
    static final class Composite implements User {
        final User[] children;
        Composite(User... children) { this.children = children; }
        @Override public void visit(StringBuilder b) {
            b.append('(');
            for (User child : children) child.visit(b);
            User.super.visit(b);
            for (User child : children) child.visit(b);
            b.append(')');
        }
    }
    static class Base { String name() { return "base"; } }
    static class Sub extends Base {
        @Override String name() { return "sub"; }
        String both(Base other) { return other.name() + super.name() + other.name(); }
    }
    static class Member { class Deeper {} }
    record Pair(int a) {}
    static final class Seven { @Override public int hashCode() { return 7; } }
    enum Color { RED { int x() { return 1; } } }
    static class Price$List {}

    static void describe(StringBuilder out, Class<?> c) {
        out.append('[').append(c.getSimpleName()).append('|').append(c.getCanonicalName()).append('|')
            .append(c.isAnonymousClass()).append(c.isLocalClass()).append(c.isMemberClass()).append('|')
            .append(c.getDeclaringClass() == null ? "-" : c.getDeclaringClass().getName()).append('|')
            .append(c.getEnclosingClass() == null ? "-" : c.getEnclosingClass().getName()).append(']');
    }

    // A private method call never lands in a subclass's method of the same name.
    static class Handler { private String open() { return "handler"; } String set() { return open(); } }
    static class Stream extends Handler { private String open() { return "stream:" + set(); } String go() { return open(); } }
    // Seven receiver classes at one virtual and one interface site: more than a compiled site keeps itself.
    interface Weigh { long weigh(int k); }
    static abstract class Shape implements Weigh { abstract int area(int k); public long weigh(int k) { return k + 7L; } }
    static final class S0 extends Shape { int area(int k) { return k; } }
    static final class S1 extends Shape { int area(int k) { return k * 2 + 1; } public long weigh(int k) { return -k; } }
    static final class S2 extends Shape { int area(int k) { return k ^ 3; } }
    static final class S3 extends Shape { int area(int k) { return k >> 1; } public long weigh(int k) { return (long) k * k; } }
    static final class S4 extends Shape { int area(int k) { return 100 - k; } }
    static final class S5 extends Shape { int area(int k) { return k * k; } public long weigh(int k) { return 5; } }
    static final class S6 extends Shape { int area(int k) { return -k; } }
    static long many(Shape[] shapes) {
        long t = 0;
        for (int r = 0; r < 300; r++) {
            for (Shape s : shapes) {
                t = t * 31 + s.area(r);
                Weigh w = s;
                t += w.weigh(r);
            }
        }
        return t;
    }
    // Calls compiled code leaves to the VM, made three compiled frames deep: natives, a lambda, string concatenation,
    // caller-sensitive lookups, a stack trace, and exceptions caught in the calling frame and in frames below it.
    static int deepThrows;
    static String level3(int k) {
        if (k % 97 == 13) throw new IllegalStateException("x" + k);
        Object o = (k & 1) == 0 ? (Object) Integer.valueOf(k) : "s" + k;
        java.util.function.IntUnaryOperator f = v -> v * 3 + k;
        StackTraceElement[] st = new Throwable().getStackTrace();
        String who = java.lang.invoke.MethodHandles.lookup().lookupClass().getSimpleName();
        return o.toString() + f.applyAsInt(k) + (System.identityHashCode(o) != 0) + who + st[0].getMethodName() + st[1].getMethodName() + st[2].getMethodName();
    }
    static String level2(int k) {
        try { return level3(k); } catch (IllegalStateException e) { if (k % 3 == 0) throw e; return "c2" + e.getMessage(); }
    }
    static String level1(int k) {
        try { return level2(k); } catch (IllegalStateException e) { deepThrows++; return "c1"; }
    }
    static long deep() {
        long t = 0;
        for (int k = 0; k < 2000; k++) t = t * 31 + level1(k).hashCode();
        return t + deepThrows;
    }
    public static void main(String[] args) {
        StringBuilder out = new StringBuilder("R:");
        out.append(deep()).append(' ');
        User leaf = new User() {};
        for (int i = 0; i < 3; i++) new Composite(new Composite(leaf), leaf).visit(out);
        Sub sub = new Sub();
        for (int i = 0; i < 3; i++) out.append(sub.both(sub));
        out.append(' ').append(new Stream().go());
        out.append(' ').append(many(new Shape[] { new S0(), new S1(), new S2(), new S3(), new S4(), new S5(), new S6(), new S3(), new S0() }));
        long wall = System.currentTimeMillis();
        out.append(' ').append(wall > 1_700_000_000_000L);
        class Local { class InLocal {} }
        Object anonymous = new Object() {};
        describe(out, Dispatch.class);
        describe(out, Member.class);
        describe(out, Member.Deeper.class);
        describe(out, Local.class);
        describe(out, Local.InLocal.class);
        describe(out, anonymous.getClass());
        describe(out, Color.RED.getClass());
        describe(out, Price$List.class);
        describe(out, Member[][].class);
        describe(out, int[].class);
        describe(out, java.util.Map.Entry.class);
        describe(out, String.class);
        out.append(new Pair(3));
        record Inside(int b) {}
        out.append(new Inside(4));
        // Calls bound at their site after the first run: each must still answer every operand the site sees.
        Object[] hashed = { null, "ab", 5, new Seven(), new Pair(9), null, new Seven(), "cd" };
        java.nio.ByteBuffer bytes = java.nio.ByteBuffer.wrap(new byte[] { 1, -2, 3, -4 });
        for (Object o : hashed) out.append(' ').append(java.util.Objects.hashCode(o));
        for (int i = 0; i < 4; i++) out.append(' ').append(bytes.get(i)).append('/').append(bytes.getShort(i & 2))
            .append('/').append(Short.reverseBytes((short) (0x01f0 + i))).append(new Pair(i));
        out.append(' ').append(texts()).append(' ').append(passing());
        throw new RuntimeException(out.toString());
    }
    // One warm site each for `length`, `charAt`, `isEmpty` and `hashCode`, seeing strings of every kind, strings
    // made in place by their constructors, another CharSequence, boxes, and indexes `charAt` rejects.
    static long look(CharSequence s, Object o, int at) {
        long sum = s.length() * 31L + o.hashCode();
        if (s instanceof String t) sum = sum * 31 + t.length() + (t.isEmpty() ? 1 : 0);
        try { return sum * 31 + s.charAt(at); } catch (IndexOutOfBoundsException e) { return -sum; }
    }
    static String texts() {
        String accented = "h\u00e9llo\u4e16\ud83d\ude00";
        CharSequence[] all = { "", "a", "minecraft:stone", accented, "\u007f\u0001", new String("copied"),
            new String(new char[] { 'c', 'h', 'a', 'r' }), new String(new byte[] { 65, 66, 67 }), new String(),
            new String(new StringBuilder("built")), new StringBuilder("builder"), "x".repeat(300), "sub string".substring(4) };
        long sum = 0;
        for (int round = 0; round < 300; round++) {
            CharSequence s = all[round % all.length];
            Object o = round % 7 == 0 ? Integer.valueOf(round) : s.toString();
            sum = sum * 1000003 + look(s, o, round % 11 - 1);
            if (round % 50 == 0) System.gc();
        }
        return Long.toString(sum);
    }
    // Arguments in registers and past the last one, handed on in another order, by static, virtual, interface and
    // private calls that recurse (so none is compiled into its caller), and throws through them.
    interface Mixer { double mix(int n, long a, double b, Object c, float d, int e, long f, String g, int h, double i); }
    static final class Left implements Mixer {
        public double mix(int n, long a, double b, Object c, float d, int e, long f, String g, int h, double i) {
            if (n == 0) { if (e % 5 == 4) throw new IllegalStateException(g + h); return a - b * 3 + c.hashCode() + d * 7 + e * 11 - f + g.length() + h * 13 - i; }
            return right.mix(n - 1, f, i, g, (float) b, h, a, c.toString(), e, d) + n;
        }
        final Mixer right;
        Left(Mixer right) { this.right = right == null ? this : right; }
    }
    static final class Right implements Mixer {
        Mixer left;
        public double mix(int n, long a, double b, Object c, float d, int e, long f, String g, int h, double i) {
            if (n == 0) return a + b + c.hashCode() + d + e + f + g.length() + h + i;
            return left.mix(n - 1, f + 1, d, g, (float) i, e, a, "" + c, h, b) - own(n, h, g, e, a);
        }
        private long own(int n, int a, Object b, int c, long d) { return n <= 0 ? a * 3L + b.hashCode() + c * 5L - d : own(n - 1, c, b, a, d ^ n); }
    }
    static double floats(int n, double a, double b, double c, double d, double e, double f, double g, double h, double i, double j, double k, double l, double m, double o, double p, float q, long r) {
        return n == 0 ? a + b * 2 + c * 3 + d * 4 + e * 5 + f * 6 + g * 7 + h * 8 + i * 9 + j * 10 + k * 11 + l * 12 + m * 13 + o * 14 + p * 15 + q * 16 + r
            : floats(n - 1, q, a, b, c, d, e, f, g, h, i, j, k, l, m, o, (float) p, r + n) + a;
    }
    static long deep(long n, long down, boolean fail) {
        if (n == 0) { if (fail) throw new ArithmeticException("bottom"); return down; }
        long got = deep(n - 1, down * 31 + n, fail);
        return got ^ n;
    }
    static boolean even(int n) { return n == 0 || odd(n - 1); }
    static boolean odd(int n) { return n != 0 && even(n - 1); }
    static long caught(int n) {
        try { return deep(n, 1, n % 2 == 0); } catch (ArithmeticException e) { return e.getStackTrace().length > n ? -n : 7; } finally { if (n == 3) count++; }
    }
    static int count;
    static synchronized long locked(int n, long v) { return n == 0 ? v : locked(n - 1, v * 3 + n) + 1; }
    static String passing() {
        Right right = new Right();
        Left left = new Left(right);
        right.left = left;
        double sum = 0; long bits = 0; int thrown = 0;
        for (int i = 0; i < 400; i++) {
            Mixer m = i % 3 == 0 ? right : i % 3 == 1 ? left : new Left(null);
            try { sum = sum * 0.5 + m.mix(i % 9, i * 1234567891L, i / 7.0, "k" + i % 4, i * 0.25f, i, -i, "g", i * 3, i - 0.5); } catch (IllegalStateException e) { thrown += e.getMessage().length(); }
            sum += floats(i % 20, 1, i, 2, 3, i * 0.5, 4, 5, 6, 7, 8, 9, 10, 11, -i, 12, i * 0.125f, i);
            bits = bits * 31 + caught(i % 40) + locked(i % 6, i) + (even(i) ? 1 : 0);
        }
        // Deeper than one run of compiled code goes.
        bits = bits * 31 + deep(1500, 5, false) + caught(1000) + (odd(1501) ? 3 : 0);
        return sum + "/" + bits + "/" + thrown + "/" + count;
    }
}
