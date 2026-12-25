/**
 * Nanoseconds per operation of compiled code: calls that are never inlined (they recurse or are too large), field and
 * array access on objects in cache, and arithmetic on locals. Each line is the best of the rounds; the sums printed
 * must match real Java. Run it on HotSpot and on blood-jvm: `sh bench/operations.sh <JDK 21 home> <blood-jvm binary>`.
 */
public class Operations {
    interface Shape { int area(int a, int b); }
    static class Node {
        int v; long w; Node next;
        int walk(int n) { return n == 0 ? v : v + next.walk(n - 1); }
    }
    static class Square implements Shape {
        int k = 3;
        public int area(int a, int b) { return a <= 0 ? k : area(a - 1, b) + b; }
    }
    static class Round extends Square { public int area(int a, int b) { return a <= 0 ? k + 1 : area(a - 1, b) - b; } }
    static class Flat extends Square { public int area(int a, int b) { return a <= 0 ? k + 2 : area(a - 1, b) ^ b; } }

    static int fib(int n) { return n < 2 ? n : fib(n - 1) + fib(n - 2); }
    static long mix(long a, int b, Object c, long d, int e) {
        if (e == 0) return a + d;
        return mix(a + b, b ^ e, c, d - a, e - 1) + (c == null ? 1 : 0);
    }
    static long calls(int n) { return fib(n); }
    static long virtualCalls(Node n, int rounds) { long s = 0; for (int i = 0; i < rounds; i++) s += n.walk(100); return s; }
    static long interfaceCalls(Shape[] all, int rounds) { long s = 0; for (int i = 0; i < rounds; i++) s += all[i % all.length].area(100, i); return s; }
    static long manyArguments(Object o, int rounds) { long s = 0; for (int i = 0; i < rounds; i++) s += mix(i, 3, o, s, 100); return s; }
    static long fieldReads(Node n, int rounds) { long s = 0; for (int i = 0; i < rounds; i++) { s += n.v; n = n.next; } return s; }
    static long fieldWrites(Node n, int rounds) { for (int i = 0; i < rounds; i++) { n.v = i; n.w += i; } return n.v + n.w; }
    static long arrayReads(int[] a, int rounds) { long s = 0; for (int r = 0; r < rounds; r++) for (int i = 0; i < a.length; i++) s += a[i]; return s; }
    static long arithmetic(int rounds) { int a = 1, b = 7; for (int i = 0; i < rounds; i++) { a = a * 31 + b; b ^= a >>> 3; } return a + b; }

    interface Work { long run(); }
    static void time(StringBuilder out, String name, double ops, Work w) {
        long best = Long.MAX_VALUE, sum = 0;
        for (int i = 0; i < 5; i++) { long t = System.nanoTime(); sum = w.run(); best = Math.min(best, System.nanoTime() - t); }
        System.out.println("OP " + name + " " + Math.round(best / ops * 100) / 100.0 + " ns sum=" + sum);
    }

    public static void main(String[] args) {
        Node[] ring = new Node[64];
        for (int i = 0; i < 64; i++) { ring[i] = new Node(); ring[i].v = i; }
        for (int i = 0; i < 64; i++) ring[i].next = ring[(i + 1) % 64];
        Shape[] shapes = { new Square(), new Round(), new Flat() };
        int[] a = new int[1000];
        for (int i = 0; i < 1000; i++) a[i] = i;
        StringBuilder out = new StringBuilder();
        time(out, "static-call", 2692537, () -> calls(30));
        time(out, "virtual-call", 2020000, () -> virtualCalls(ring[0], 20000));
        time(out, "interface-call", 2020000, () -> interfaceCalls(shapes, 20000));
        time(out, "five-argument-call", 2020000, () -> manyArguments(out, 20000));
        time(out, "field-read", 6000000, () -> fieldReads(ring[0], 3000000));
        time(out, "field-write", 9000000, () -> fieldWrites(ring[1], 3000000));
        time(out, "array-read", 5000000, () -> arrayReads(a, 5000));
        time(out, "arithmetic", 5000000, () -> arithmetic(5000000));
    }
}
