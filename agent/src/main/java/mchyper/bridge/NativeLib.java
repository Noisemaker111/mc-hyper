// Loads the Blood library (libmchyper.so, mchyper.dll) once (System.load of an absolute path, bootstrap loader), checks its ABI against Native.ABI; any failure leaves the server stock.
package mchyper.bridge;

import java.io.File;

public final class NativeLib {
    private static volatile boolean loaded;
    private static volatile String status = "not loaded";

    private NativeLib() {}

    private static final boolean WINDOWS = System.getProperty("os.name").startsWith("Windows");

    /** Where the jar keeps the library for this machine; null when none is built for it. */
    private static String entry() {
        String os = System.getProperty("os.name").toLowerCase(java.util.Locale.ROOT), arch = System.getProperty("os.arch");
        if (!arch.equals("amd64") && !arch.equals("x86_64")) return null;
        if (os.startsWith("linux")) return "mchyper/native/linux-x86_64/libmchyper.so";
        if (os.startsWith("windows")) return "mchyper/native/windows-x86_64/mchyper.dll";
        return null;
    }

    /** The library shipped inside the agent jar, written to a private temporary file; null when the jar has none for this machine. */
    private static File unpack() throws java.io.IOException {
        String entry = entry();
        if (entry == null) return null;
        java.io.InputStream in = mchyper.agent.Resources.open(entry);
        if (in == null) return null;
        try {
            // Windows keeps a loaded DLL locked, so deleteOnExit cannot remove it: earlier runs' files go here instead.
            if (WINDOWS) sweep();
            File f = File.createTempFile("mchyper-", WINDOWS ? ".dll" : ".so");
            f.deleteOnExit();
            java.nio.file.Files.copy(in, f.toPath(), java.nio.file.StandardCopyOption.REPLACE_EXISTING);
            return f;
        } finally {
            in.close();
        }
    }

    /** Deletes day-old unpacked libraries. One a running game still holds refuses the delete and stays. */
    private static void sweep() {
        File[] old = new File(System.getProperty("java.io.tmpdir")).listFiles();
        if (old == null) return;
        for (File f : old) {
            String n = f.getName();
            if (n.startsWith("mchyper-") && n.endsWith(".dll") && System.currentTimeMillis() - f.lastModified() > 86_400_000L) f.delete();
        }
    }

    /**
     * Why this CPU cannot run the library (it is compiled for x86-64-v3; an older CPU would die on an illegal instruction), or
     * null when it can. Linux reads the CPU's flags; Windows has no such file, so it asks what HotSpot itself detected.
     */
    private static String cpuProblem() {
        try {
            if (WINDOWS) {
                Class<?> type = Class.forName("com.sun.management.HotSpotDiagnosticMXBean");
                Object bean = java.lang.management.ManagementFactory.class.getMethod("getPlatformMXBean", Class.class).invoke(null, type);
                java.lang.reflect.Method option = type.getMethod("getVMOption", String.class);
                Class<?> value = Class.forName("com.sun.management.VMOption");
                if (Integer.parseInt((String) value.getMethod("getValue").invoke(option.invoke(bean, "UseAVX"))) < 2) return "this CPU lacks x86-64-v3 (HotSpot's UseAVX is below 2)";
                for (String flag : new String[] {"UseFMA", "UseBMI2Instructions"})
                    if (!"true".equals(value.getMethod("getValue").invoke(option.invoke(bean, flag)))) return "this CPU lacks x86-64-v3 (HotSpot's " + flag + " is off)";
                return null;
            }
            String info = new String(java.nio.file.Files.readAllBytes(java.nio.file.Paths.get("/proc/cpuinfo")), "ISO-8859-1");
            for (String flag : new String[] {"avx2", "bmi2", "fma", "movbe"}) if (!info.contains(" " + flag + " ")) return "this CPU lacks x86-64-v3 (" + flag + ")";
            return null;
        } catch (Exception e) {
            return "cannot tell whether this CPU has x86-64-v3: " + e;
        }
    }

    /** Loads from {@code path}, else the library inside the agent jar. Returns whether native calls are usable. */
    public static synchronized boolean load(String path, File agentJar) {
        if (loaded) return true;
        if (entry() == null) {
            status = "no library is built for " + System.getProperty("os.name") + " " + System.getProperty("os.arch");
            return false;
        }
        String cpu = cpuProblem();
        if (cpu != null) {
            status = cpu;
            return false;
        }
        File f;
        try {
            f = path != null ? new File(path) : agentJar == null ? null : unpack();
        } catch (java.io.IOException e) {
            status = "could not unpack the library: " + e;
            return false;
        }
        if (f == null || !f.isFile()) {
            status = f == null ? "this jar was built without the library for this machine" : "no library at " + f;
            return false;
        }
        try {
            System.load(f.getAbsolutePath());
            int abi = Native.abiVersion();
            if (abi != Native.ABI) {
                status = f + " has ABI " + abi + ", agent needs " + Native.ABI;
                return false;
            }
            java.nio.ByteBuffer probe = java.nio.ByteBuffer.allocateDirect(8);
            if (Native.address(probe) == 0) {
                status = "this Java hides direct buffer addresses";
                return false;
            }
            loaded = true;
            status = "loaded " + f;
            return true;
        } catch (Throwable t) {
            status = f + ": " + t;
            return false;
        }
    }

    public static boolean loaded() { return loaded; }

    public static String status() { return status; }
}
