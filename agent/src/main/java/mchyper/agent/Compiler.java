// Keeps HotSpot's optimising compiler off code that only runs while classes load. It compiled our class reader 17 times in one start (every new kind of
// visitor threw the last try away): 18 s of processor time, more than all the rest the drop-in added to compiling. The loaders' own copy of it and Mixin go
// the same way, on Fabric, Forge and NeoForge alike. The light compiler's code stays.
package mchyper.agent;

import java.io.*;
import java.lang.management.ManagementFactory;
import javax.management.MBeanServer;
import javax.management.ObjectName;

final class Compiler {
    private Compiler() {}

    /** What reads and changes classes. The bridge is not here: the game calls it all day. */
    private static final String[] LOADING = {"mchyper/shaded/*.*", "mchyper/patch/*.*", "mchyper/agent/*.*", "mchyper/discovery/*.*", "org/objectweb/asm/*.*", "org/spongepowered/asm/*.*"};

    /** On a thread of its own: Java's management classes take a moment to load, and nothing waits for this. */
    static void start() {
        Thread t = new Thread(new Runnable() {
            @Override public void run() { Log.info("optimising compiler: " + spare()); }
        }, "mc-hyper compiler");
        t.setDaemon(true);
        t.start();
    }

    /** What happened, for the log. The same command as `jcmd PID Compiler.directives_add FILE`, Java 9 and later. */
    private static String spare() {
        File f = null;
        try {
            StringBuilder match = new StringBuilder();
            for (String m : LOADING) match.append(match.length() > 0 ? ", " : "").append('"').append(m).append('"');
            f = File.createTempFile("mc-hyper", ".json");
            Writer w = new OutputStreamWriter(new FileOutputStream(f), "UTF-8");
            try { w.write("[{match: [" + match + "], c2: {Exclude: true}}]\n"); } finally { w.close(); }
            MBeanServer s = ManagementFactory.getPlatformMBeanServer();
            Object said = s.invoke(new ObjectName("com.sun.management:type=DiagnosticCommand"), "compilerDirectivesAdd", new Object[] {new String[] {f.getPath()}}, new String[] {String[].class.getName()});
            return "kept off class loading (" + String.valueOf(said).trim() + ")";
        } catch (Throwable t) {
            return "treats class loading like the game: " + t;
        } finally {
            if (f != null) f.delete();
        }
    }
}
