package bench;

import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;

/**
 * The block state cache of the real Mojang 1.21.1 server jar (obfuscated names), without the rest of the boot.
 * It marks Bootstrap (akt) as started, as Bootstrap.bootStrap does first, and initializes only Blocks (dga): that
 * registers every block and builds the cache of each of their 26,684 states (BlockState.initCache), the same work as
 * Blocks.rebuildCache (dga.a), which then runs RB_PASSES times. Every second a watcher prints the states cached so
 * far with the process's wall and CPU time, so a run cut short still measures states cached per CPU second.
 */
public class BlocksCache1211 {
    static final long START = System.nanoTime();

    /** utime + stime of this process in ms (Linux), or -1. */
    static long cpuMs() {
        try {
            String[] stat = Files.readString(Path.of("/proc/self/stat")).split("\\) ")[1].split(" ");
            return (Long.parseLong(stat[11]) + Long.parseLong(stat[12])) * 10;
        } catch (Exception e) {
            return -1;
        }
    }

    public static void main(String[] args) throws Exception {
        Class.forName("ab").getMethod("a").invoke(null); // SharedConstants.tryDetectVersion
        Field started = Class.forName("akt").getDeclaredField("c"); // Bootstrap.isBootstrapped
        started.setAccessible(true);
        started.setBoolean(null, true);
        Thread watch = new Thread(() -> {
            try {
                Thread.sleep(3000); // Block (dfy) is initialized by then; touching it earlier would initialize it here
                Field registry = Class.forName("dfy").getDeclaredField("q"); // Block.BLOCK_STATE_REGISTRY
                registry.setAccessible(true);
                Object mapper = registry.get(null);
                Field byId = null;
                for (Field f : mapper.getClass().getDeclaredFields()) if (List.class.isAssignableFrom(f.getType())) byId = f;
                byId.setAccessible(true);
                while (true) {
                    System.out.println("AT " + (System.nanoTime() - START) / 1000000 + "ms cpu=" + cpuMs() + "ms states=" + ((List<?>) byId.get(mapper)).size());
                    Thread.sleep(1000);
                }
            } catch (Exception e) {
                System.out.println("WATCH " + e);
            }
        });
        watch.setDaemon(true);
        watch.start();
        Class<?> blocks = Class.forName("dga");
        System.out.println("BLOCKS " + (System.nanoTime() - START) / 1000000 + "ms cpu=" + cpuMs() + "ms");
        Method rebuild = blocks.getDeclaredMethod("a");
        rebuild.setAccessible(true);
        String passes = System.getenv("RB_PASSES");
        for (int i = 0, n = passes == null ? 1 : Integer.parseInt(passes); i < n; i++) {
            long s = System.nanoTime();
            rebuild.invoke(null);
            System.out.println("REBUILD " + (System.nanoTime() - s) / 1000000 + "ms");
        }
    }
}
