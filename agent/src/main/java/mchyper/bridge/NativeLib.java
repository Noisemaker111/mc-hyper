// Loads libmchyper.so once (System.load of an absolute path, bootstrap loader), checks its ABI against Native.ABI; any failure leaves the server stock.
package mchyper.bridge;

import java.io.File;

public final class NativeLib {
    private static volatile boolean loaded;
    private static volatile String status = "not loaded";

    private NativeLib() {}

    /** Loads from {@code path}, else libmchyper.so next to the agent jar. Returns whether native calls are usable. */
    public static synchronized boolean load(String path, File agentJar) {
        if (loaded) return true;
        File f = path != null ? new File(path) : agentJar == null ? null : new File(agentJar.getAbsoluteFile().getParentFile(), "libmchyper.so");
        if (f == null || !f.isFile()) {
            status = "no library at " + f;
            return false;
        }
        try {
            System.load(f.getAbsolutePath());
            int abi = Native.abiVersion();
            if (abi != Native.ABI) {
                status = f + " has ABI " + abi + ", agent needs " + Native.ABI;
                return false;
            }
            int cpu = Native.cpuFeatures();
            loaded = true;
            status = "loaded " + f + " (cpu 0x" + Integer.toHexString(cpu) + ((cpu & Native.CPU_AVX2_ACTIVE) != 0 ? ", AVX2 kernels" : ", scalar kernels") + ")";
            return true;
        } catch (Throwable t) {
            status = f + ": " + t;
            return false;
        }
    }

    public static boolean loaded() { return loaded; }

    public static String status() { return status; }
}
