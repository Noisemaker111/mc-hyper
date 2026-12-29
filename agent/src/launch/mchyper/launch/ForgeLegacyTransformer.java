// Forge 1.12.2 (LaunchWrapper / Java 8) IClassTransformer: extracts the nested engine jar into LaunchClassLoader,
// starts Agent in direct-transformer mode (no Instrumentation / -javaagent needed), and forwards every loaded class.
package mchyper.launch;

import java.io.File;
import java.lang.reflect.Method;
import net.minecraft.launchwrapper.IClassTransformer;
import net.minecraft.launchwrapper.Launch;
import net.minecraft.launchwrapper.LaunchClassLoader;

public final class ForgeLegacyTransformer implements IClassTransformer {
    private static volatile Method transformMethod;
    private static volatile Object alwaysReads;
    private static volatile boolean initialized;

    public ForgeLegacyTransformer() { init(); }

    private static synchronized void init() {
        if (initialized) return;
        initialized = true;
        if (System.getProperty("mchyper.running") != null) return;
        try {
            File jar = Boot.extractEngine();
            LaunchClassLoader cl = Launch.classLoader;
            if (cl == null) throw new IllegalStateException("Launch.classLoader is null");
            cl.addTransformerExclusion("mchyper.");
            cl.addURL(jar.toURI().toURL());
            Class<?> agent = Class.forName("mchyper.agent.Agent", true, cl);
            Class<?> reads = Class.forName("mchyper.agent.Agent$Reads", true, cl);
            alwaysReads = agent.getDeclaredField("ALWAYS").get(null);
            transformMethod = agent.getMethod("transform", ClassLoader.class, String.class, byte[].class, reads);
            agent.getMethod("startDirect", String.class, File.class).invoke(null, System.getProperty("mchyper.args", ""), jar);
            System.setProperty("mchyper.running", "true");
            System.out.println("[mc-hyper] started from Forge 1.12.2 LaunchWrapper (direct transformer, no -javaagent)");
        } catch (Throwable t) {
            Throwable why = t instanceof java.lang.reflect.InvocationTargetException ? t.getCause() : t;
            System.err.println("[mc-hyper] NOT RUNNING on Forge 1.12.2: " + why);
            why.printStackTrace();
        }
    }

    @Override public byte[] transform(String name, String transformedName, byte[] basicClass) {
        Method m = transformMethod;
        if (m == null || basicClass == null || transformedName == null) return basicClass;
        if (transformedName.startsWith("mchyper.")) return basicClass;
        try {
            byte[] out = (byte[]) m.invoke(null, Launch.classLoader, transformedName.replace('.', '/'), basicClass, alwaysReads);
            return out != null ? out : basicClass;
        } catch (Throwable t) {
            return basicClass;
        }
    }
}
