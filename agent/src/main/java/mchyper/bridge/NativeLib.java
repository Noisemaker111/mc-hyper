// Loads libmchyper.so once (System.load of an absolute path, bootstrap loader), checks its ABI against Native.ABI; any failure leaves the server stock.
package mchyper.bridge;

import java.io.File;

public final class NativeLib {
    private static volatile boolean loaded;
    private static volatile String status = "not loaded";

    private NativeLib() {}

    /** The library shipped inside the agent jar, written to a private temporary file; null when the jar has none for this machine. */
    private static File unpack() throws java.io.IOException {
        String os = System.getProperty("os.name").toLowerCase(java.util.Locale.ROOT), arch = System.getProperty("os.arch");
        if (!os.contains("linux") || !(arch.equals("amd64") || arch.equals("x86_64"))) return null;
        java.io.InputStream in = mchyper.agent.Resources.open("mchyper/native/linux-x86_64/libmchyper.so");
        if (in == null) return null;
        try {
            File f = File.createTempFile("mchyper-", ".so");
            f.deleteOnExit();
            java.nio.file.Files.copy(in, f.toPath(), java.nio.file.StandardCopyOption.REPLACE_EXISTING);
            return f;
        } finally {
            in.close();
        }
    }

    /** x86-64-v3 is what the library is compiled for; an older CPU would die on an illegal instruction, so it stays stock. */
    private static boolean cpuSupported() {
        try {
            String info = new String(java.nio.file.Files.readAllBytes(java.nio.file.Paths.get("/proc/cpuinfo")), "ISO-8859-1");
            for (String flag : new String[] {"avx2", "bmi2", "fma", "movbe"}) if (!info.contains(" " + flag + " ")) return false;
            return true;
        } catch (java.io.IOException e) {
            return false;
        }
    }

    /** Loads from {@code path}, else the library inside the agent jar. Returns whether native calls are usable. */
    public static synchronized boolean load(String path, File agentJar) {
        if (loaded) return true;
        if (!cpuSupported()) {
            status = "this CPU lacks x86-64-v3 (AVX2)";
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
            status = f == null ? "no library for this machine in the jar" : "no library at " + f;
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
