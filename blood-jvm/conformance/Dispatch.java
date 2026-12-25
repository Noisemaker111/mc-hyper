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
        out.append(' ').append(texts());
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
}
