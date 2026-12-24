/** `super.m()` through an interface default and `x.m()` share one constant: each keeps its own target. */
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
    public static void main(String[] args) {
        StringBuilder out = new StringBuilder("R:");
        User leaf = new User() {};
        for (int i = 0; i < 3; i++) new Composite(new Composite(leaf), leaf).visit(out);
        Sub sub = new Sub();
        for (int i = 0; i < 3; i++) out.append(sub.both(sub));
        long wall = System.currentTimeMillis();
        out.append(' ').append(wall > 1_700_000_000_000L);
        throw new RuntimeException(out.toString());
    }
}
