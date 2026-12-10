// Premain entry: puts this jar on the bootstrap class path so every loader (LaunchWrapper, Knot, ModLauncher, Paper) sees one copy of mchyper.*, then starts Agent there.
package mchyper.agent;

import java.io.File;
import java.lang.instrument.Instrumentation;
import java.util.jar.JarFile;

public final class Boot {
    private Boot() {}

    public static void premain(String args, Instrumentation inst) { boot(args, inst); }

    public static void agentmain(String args, Instrumentation inst) { boot(args, inst); }

    private static void boot(String args, Instrumentation inst) {
        try {
            File jar = new File(Boot.class.getProtectionDomain().getCodeSource().getLocation().toURI());
            inst.appendToBootstrapClassLoaderSearch(new JarFile(jar));
            Class<?> agent = Class.forName("mchyper.agent.Agent", true, null);
            agent.getMethod("start", String.class, Instrumentation.class, File.class).invoke(null, args, inst, jar);
        } catch (Throwable t) {
            // Fail closed: the server runs stock.
            System.out.println("[mc-hyper] not started, server runs stock: " + t);
        }
    }
}
