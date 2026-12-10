// Which compression backend the patched Deflater/Inflater use this run (native, java-reference, or none = stays stock), set once by the agent.
package mchyper.bridge;

import java.io.File;

public final class Bridge {
    private static volatile Backend backend;
    private static volatile String status = "off";

    private Bridge() {}

    /**
     * @param which "native" (default), "java" (reference backend for tests), or "off"
     * @param fault null, or "deflate"/"inflate"/"deflate,inflate" to corrupt results on purpose (shadow verification proof)
     */
    public static synchronized boolean configure(String which, String nativePath, File agentJar, String fault, long warmup, long every) {
        Shadow.warmup = warmup;
        Shadow.every = Math.max(1, every);
        Backend b = null;
        if ("native".equals(which)) {
            if (NativeLib.load(nativePath, agentJar)) b = new Backend.NativeBackend();
            status = "native: " + NativeLib.status();
        } else if ("java".equals(which)) {
            b = new Backend.JavaBackend();
            status = "java-reference backend (test only, no speed-up)";
        } else {
            status = "off";
        }
        if (b != null && fault != null && !fault.isEmpty()) {
            b = new Backend.Faulty(b, fault);
            status += "; FAULT INJECTION " + fault;
        }
        backend = b;
        return b != null;
    }

    static Backend backend() { return backend; }

    public static boolean active() { return backend != null; }

    public static String status() { return status; }

    /** Test hook: installs a backend directly. */
    public static void testBackend(String which, String fault) { configure(which, null, null, fault, Shadow.warmup, Shadow.every); }
}
