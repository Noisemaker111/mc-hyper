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
    public static void main(String[] args) {
        StringBuilder out = new StringBuilder("R:");
        User leaf = new User() {};
        for (int i = 0; i < 3; i++) new Composite(new Composite(leaf), leaf).visit(out);
        Sub sub = new Sub();
        for (int i = 0; i < 3; i++) out.append(sub.both(sub));
        out.append(' ').append(new Stream().go());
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
        throw new RuntimeException(out.toString());
    }
}
