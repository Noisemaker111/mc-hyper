// Starts the engine from any door: -javaagent, or a loader that found this jar in mods/. The engine jar nested in this one goes on the bootstrap class path, so every loader (LaunchWrapper, Knot, ModLauncher, Paper) sees one copy of mchyper.* and none scans it.
package mchyper.launch;

import java.io.File;
import java.io.InputStream;
import java.lang.instrument.Instrumentation;
import java.nio.file.Files;
import java.nio.file.StandardCopyOption;
import java.util.jar.JarFile;

public final class Boot {
    private Boot() {}

    /** Set when the engine is running, so a second door (a launch argument and the mods folder) does nothing. */
    private static final String RUNNING = "mchyper.running";

    public static void premain(String args, Instrumentation inst) { boot(args, inst); }

    public static void agentmain(String args, Instrumentation inst) { boot(args, inst); }

    static File extractEngine() throws Exception {
        if (System.getProperty("os.name").startsWith("Windows")) sweep();
        File jar = File.createTempFile("mc-hyper-engine-", ".jar");
        jar.deleteOnExit();
        InputStream in = Boot.class.getResourceAsStream("/mc-hyper-engine.jar");
        if (in == null) throw new IllegalStateException("the engine is missing from this jar");
        try { Files.copy(in, jar.toPath(), StandardCopyOption.REPLACE_EXISTING); } finally { in.close(); }
        return jar;
    }

    private static void boot(String args, Instrumentation inst) {
        if (System.getProperty(RUNNING) != null) return;
        try {
            File jar = extractEngine();
            inst.appendToBootstrapClassLoaderSearch(new JarFile(jar));
            Class<?> agent = Class.forName("mchyper.agent.Agent", true, null);
            agent.getMethod("start", String.class, Instrumentation.class, File.class).invoke(null, args, inst, jar);
            System.setProperty(RUNNING, "true");
        } catch (Throwable t) {
            Throwable why = t instanceof java.lang.reflect.InvocationTargetException ? t.getCause() : t;
            System.err.println("[mc-hyper] NOT RUNNING, the game runs at stock speed: " + why);
            why.printStackTrace();
        }
    }

    /** Windows keeps the jar on the boot class path locked, so deleteOnExit cannot remove it: day-old ones go here instead. */
    private static void sweep() {
        File[] old = new File(System.getProperty("java.io.tmpdir")).listFiles();
        if (old == null) return;
        for (File f : old) {
            String n = f.getName();
            if (n.startsWith("mc-hyper-engine-") && n.endsWith(".jar") && System.currentTimeMillis() - f.lastModified() > 86_400_000L) f.delete();
        }
    }

    /** Called by a loader entry point: loads this same jar as an agent into the running JVM. */
    static void fromLoader(String loader) {
        if (System.getProperty(RUNNING) != null) return;
        try {
            // Reflective: Attach needs Java 16 and this class must still load on Java 8.
            Class.forName("mchyper.launch.Attach", true, Boot.class.getClassLoader()).getDeclaredMethod("self").invoke(null);
            if (System.getProperty(RUNNING) == null) throw new IllegalStateException("the JVM accepted the agent but it did not start");
            System.out.println("[mc-hyper] started from " + loader);
        } catch (Throwable e) {
            Throwable t = e instanceof java.lang.reflect.InvocationTargetException ? e.getCause() : e;
            System.err.println("[mc-hyper] NOT RUNNING, the game runs at stock speed: could not start from " + loader + " (" + t
                + "). Add -javaagent:mods/<this jar> to the Java arguments instead.");
        }
    }
}
