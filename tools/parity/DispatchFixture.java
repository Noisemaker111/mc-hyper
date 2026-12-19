public final class DispatchFixture {
    interface Op { int apply(int x); }
    static class Base implements Op {
        int state;
        public int apply(int x) { return state += x; }
        public long apply(long x) { return state -= 100; }
    }
    static final class Child extends Base {
        public int apply(int x) { return super.apply(3 * x); }
    }
    static int saved;
    public static int virtual(int x) {
        Base b = new Child();
        b.apply(x);
        return b.state;
    }
    public static int bound(int x) {
        Base b = new Child();
        Op cb = b::apply;
        cb.apply(x);
        return b.state;
    }
    public static int captured(int x) {
        int offset = x + 1;
        Op cb = v -> saved += offset + v;
        return cb.apply(x);
    }
    public static int read(int x) { return saved + x; }
}
