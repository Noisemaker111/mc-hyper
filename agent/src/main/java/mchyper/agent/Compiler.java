// Keeps HotSpot's optimising compiler (C2) focused on genuine hot inner loops with a tight graph budget,
// while keeping C2 off loaders, Mixin, codecs, DFU, replaced vanilla methods, Hyper* JNI glue, and cold mod/worldgen code.
// HotSpot's C1 native compiler still compiles everything else in a fraction of the CPU.
package mchyper.agent;

import java.io.*;
import java.lang.management.ManagementFactory;
import javax.management.MBeanServer;
import javax.management.ObjectName;

final class Compiler {
    private Compiler() {}

    /** Replaced vanilla methods/classes that only run on 1-in-64 shadow checks or cold fallbacks: never waste C2 on them. */
    private static final String[] REPLACED = {
        "net/minecraft/world/level/levelgen/DensityFunctions*.*",
        "net/minecraft/world/level/levelgen/NoiseChunk*.*",
        "net/minecraft/world/level/levelgen/Aquifer$NoiseBasedAquifer.*",
        "net/minecraft/world/level/levelgen/SurfaceRules*.*",
        "net/minecraft/world/level/levelgen/SurfaceSystem.buildSurface",
        "net/minecraft/world/level/levelgen/synth/PerlinNoise.*",
        "net/minecraft/world/level/levelgen/synth/ImprovedNoise.*",
        "net/minecraft/world/level/levelgen/synth/NormalNoise.*",
        "net/minecraft/world/level/levelgen/synth/BlendedNoise.*",
        "net/minecraft/world/level/biome/Climate$RTree*.*",
        "net/minecraft/world/level/biome/Climate$Sampler.mchyper$sample",
        "net/minecraft/world/level/biome/BiomeManager.getBiome",
        "net/minecraft/world/level/lighting/LightEngine.propagateIncreases",
        "net/minecraft/world/level/lighting/BlockLightEngine.propagateIncrease",
        "net/minecraft/world/level/lighting/SkyLightEngine.propagateIncrease",
        "net/minecraft/world/level/pathfinder/PathFinder.findPath",
        "net/minecraft/world/level/chunk/PalettedContainer.pack",
        "net/minecraft/world/level/material/FlowingFluid.getSpread"
    };

    /** Hot core runtime packages that genuinely benefit from C2 (with a tight node budget; heavy SIMD runs in Blood). */
    private static final String[] HOT_C2 = {
        "java/lang/*.*",
        "java/util/*.*",
        "java/nio/*.*",
        "it/unimi/dsi/fastutil/*.*",
        "io/netty/buffer/*.*",
        "net/minecraft/core/BlockPos*.*",
        "net/minecraft/util/Mth.*",
        "net/minecraft/util/SimpleBitStorage.*",
        "net/minecraft/world/phys/*.*",
        "net/minecraft/world/entity/*.*",
        "net/minecraft/world/level/Level.*",
        "net/minecraft/world/level/chunk/*.*",
        "net/minecraft/world/level/block/*.*",
        "net/minecraft/server/level/ServerLevel.*",
        "net/minecraft/server/level/ServerChunkCache.*",
        "net/minecraft/server/level/ChunkMap.*",
        "mchyper/bridge/Shadow.sample",
        "mchyper/bridge/Terrain.next",
        "mchyper/bridge/ClimateTree.find",
        "mchyper/bridge/BiomeSampler.sample",
        "mchyper/bridge/NbtOut.*",
        "mchyper/bridge/NbtIn.*"
    };

    /** On a thread of its own: Java's management classes take a moment to load, and nothing waits for this. */
    static void start() {
        Thread t = new Thread(new Runnable() {
            @Override public void run() { Log.info("optimising compiler: " + spare()); }
        }, "mc-hyper compiler");
        t.setDaemon(true);
        t.start();
    }

    private static String list(String[] patterns) {
        StringBuilder sb = new StringBuilder();
        for (String m : patterns) sb.append(sb.length() > 0 ? ", " : "").append('"').append(m).append('"');
        return sb.toString();
    }

    /** What happened, for the log. The same command as `jcmd PID Compiler.directives_add FILE`, Java 9 and later. */
    private static String spare() {
        File f = null;
        try {
            f = File.createTempFile("mc-hyper", ".json");
            Writer w = new OutputStreamWriter(new FileOutputStream(f), "UTF-8");
            try {
                // First-match wins in HotSpot:
                // 1. Replaced vanilla methods (shadow-only): C2 excluded.
                // 2. Genuine hot core runtime packages: C2 enabled with tight node budget (8000) & no SuperWord vectorization.
                // 3. Everything else (loaders, Mixin, DFU, codecs, registries, cold mod/worldgen/Hyper glue): C1 native only.
                w.write("["
                    + "{match: [" + list(REPLACED) + "], c2: {Exclude: true}}, "
                    + "{match: [" + list(HOT_C2) + "], c2: {MaxNodeLimit: 8000, Vectorize: false}}, "
                    + "{match: [\"*.*\"], c2: {Exclude: true}}"
                    + "]\n");
            } finally { w.close(); }
            MBeanServer s = ManagementFactory.getPlatformMBeanServer();
            Object said = s.invoke(new ObjectName("com.sun.management:type=DiagnosticCommand"), "compilerDirectivesAdd", new Object[] {new String[] {f.getPath()}}, new String[] {String[].class.getName()});
            return "focused on hot loops (" + String.valueOf(said).trim() + ")";
        } catch (Throwable t) {
            return "treats class loading like the game: " + t;
        } finally {
            if (f != null) f.delete();
        }
    }
}
