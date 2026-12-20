// Interpreter call-overhead benchmark (crates/mchyper-server/examples/call_overhead.rs).
// Each method runs `n` calls of a trivial callee so wall time / n is the
// per-call cost of the runtime's invoke path, not of the callee.
public final class CallBench {
    private int bias = 1;

    static int leaf(int x) { return x + 1; }

    int virt(int x) { return x ^ bias; }

    public static int staticCalls(int n) {
        int a = 0;
        for (int i = 0; i < n; i++) a = leaf(a);
        return a;
    }

    public static int virtualCalls(int n) {
        CallBench b = new CallBench();
        int a = 0;
        for (int i = 0; i < n; i++) a += b.virt(i);
        return a;
    }

    public static int stringCalls(int n) {
        String s = "hello world";
        int a = 0;
        for (int i = 0; i < n; i++) a += s.codePointAt(i & 7);
        return a;
    }
}
