// Which compression backend the patched Deflater/Inflater use this run (native, java-reference, or none = stays stock), set once by the agent.
package mchyper.bridge;

import java.io.File;

public final class Bridge {
    private static volatile Backend backend;
    /** Deflate inputs shorter than this stay on stock zlib (agent option deflateMin). */
    public static volatile int minDeflate = 2048;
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
        ListIndex.fault = fault != null && fault.contains("f1");
        ClimateTree.fault = fault != null && fault.contains("climate");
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

    // ---- the classes patched game code references ----

    public static final String[] HIDDEN = gameClasses();

    /** mchyper/game-classes.txt: one class per line. */
    private static String[] gameClasses() {
        try {
            java.io.InputStream in = mchyper.agent.Resources.open("mchyper/game-classes.txt");
            if (in == null) throw new java.io.FileNotFoundException("mchyper/game-classes.txt");
            java.util.List<String> names = new java.util.ArrayList<String>();
            java.io.BufferedReader r = new java.io.BufferedReader(new java.io.InputStreamReader(in, "UTF-8"));
            try {
                for (String l; (l = r.readLine()) != null; ) if (!l.isEmpty() && !l.startsWith("#")) names.add(l.trim());
            } finally {
                r.close();
            }
            return names.toArray(new String[0]);
        } catch (java.io.IOException e) {
            throw new IllegalStateException("the engine jar is incomplete", e);
        }
    }
    private static final Class<?>[] defined = new Class<?>[HIDDEN.length];
    private static volatile String hiddenStatus = "not defined";

    /**
     * Defines the classes patched game code references (HIDDEN) in this class's loader (the boot loader under the agent) from the .bin entries
     * Pack stored them as. Java 9+: Lookup.defineClass; Java 8: sun.misc.Unsafe.defineClass. Returns whether all exist.
     */
    public static synchronized boolean defineHidden() {
        if (defined[HIDDEN.length - 1] != null) return true;
        try {
            for (int i = 0; i < HIDDEN.length; i++) {
                String res = HIDDEN[i].replace('.', '/') + ".bin";
                java.io.InputStream in = mchyper.agent.Resources.open(res);
                if (in == null) {
                    // a plain build (tests compiled against classes): the class is an ordinary .class resource
                    defined[i] = Class.forName(HIDDEN[i], false, Bridge.class.getClassLoader());
                    continue;
                }
                byte[] b;
                try {
                    java.io.ByteArrayOutputStream o = new java.io.ByteArrayOutputStream();
                    byte[] buf = new byte[8192];
                    for (int n; (n = in.read(buf)) > 0; ) o.write(buf, 0, n);
                    b = o.toByteArray();
                } finally {
                    in.close();
                }
                defined[i] = define(HIDDEN[i], b);
            }
            hiddenStatus = "defined in " + (Bridge.class.getClassLoader() == null ? "the boot loader" : Bridge.class.getClassLoader());
            return true;
        } catch (Throwable t) {
            hiddenStatus = "could not define the bridge classes: " + t;
            return false;
        }
    }

    private static Class<?> define(String name, byte[] b) throws Exception {
        try {
            Object lookup = java.lang.invoke.MethodHandles.lookup();
            return (Class<?>) lookup.getClass().getMethod("defineClass", byte[].class).invoke(lookup, (Object) b);
        } catch (NoSuchMethodException java8) {
            java.lang.reflect.Field f = Class.forName("sun.misc.Unsafe").getDeclaredField("theUnsafe");
            f.setAccessible(true);
            Object unsafe = f.get(null);
            return (Class<?>) unsafe.getClass().getMethod("defineClass", String.class, byte[].class, int.class, int.class, ClassLoader.class,
                java.security.ProtectionDomain.class).invoke(unsafe, name, b, 0, b.length, Bridge.class.getClassLoader(), Bridge.class.getProtectionDomain());
        }
    }

    public static String hiddenStatus() { return hiddenStatus; }

    /** Whether code defined by {@code loader} resolves every bridge class to exactly ours; if not, patching its classes would break them. */
    public static boolean visibleFrom(ClassLoader loader) {
        if (!defineHidden()) return false;
        for (int i = 0; i < HIDDEN.length; i++) {
            try {
                if (Class.forName(HIDDEN[i], false, loader) != defined[i]) return false;
            } catch (Throwable t) {
                return false;
            }
        }
        return true;
    }

    /** Test hook: toggles F1 fault injection directly. */
    public static void testF1Fault(boolean on) { ListIndex.fault = on; }

    /** Test hook: installs a backend directly. */
    public static void testBackend(String which, String fault) { configure(which, null, null, fault, Shadow.warmup, Shadow.every); }
}
