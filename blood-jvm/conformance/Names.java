/** Class names as reflection reports them: member, local, anonymous, lambda, arrays and a `$` in a top-level name. */
public class Names {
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

    public static void main(String[] args) {
        StringBuilder out = new StringBuilder("R:");
        class Local { class InLocal {} }
        Object anonymous = new Object() {};
        describe(out, Names.class);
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
