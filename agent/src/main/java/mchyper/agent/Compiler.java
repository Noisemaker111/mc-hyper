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

    /** What reads and changes classes, runs at startup/loading, or only checks 1-in-64 shadow samples. Hot game, bridge, and Hyper* paths stay on C2. */
    private static final String[] LOADING = {
        "mchyper/shaded/*.*",
        "mchyper/patch/*.*",
        "mchyper/agent/*.*",
        "mchyper/discovery/*.*",
        "org/objectweb/asm/*.*",
        "org/spongepowered/asm/*.*",
        "com/llamalad7/mixinextras/*.*",
        "cpw/mods/modlauncher/*.*",
        "net/neoforged/fml/loading/*.*",
        "net/neoforged/fml/javafmlmod/*.*",
        "net/neoforged/fml/config/*.*",
        "net/neoforged/fml/core/*.*",
        "net/neoforged/fml/event/*.*",
        "net/neoforged/jarjar/*.*",
        "net/neoforged/neoforgespi/*.*",
        "net/fabricmc/loader/impl/discovery/*.*",
        "net/fabricmc/loader/impl/launch/*.*",
        "net/fabricmc/loader/impl/transformer/*.*",
        "com/mojang/datafixers/*.*",
        "com/google/gson/*.*",
        "com/electronwill/nightconfig/*.*",
        "org/apache/logging/log4j/*.*",
        "net/minecraft/server/packs/*.*",
        "net/minecraft/resources/RegistryDataLoader*.*",
        "net/minecraft/tags/TagLoader*.*",
        "net/minecraft/advancements/AdvancementTree*.*",
        "net/minecraft/commands/Commands*.*",
        "com/mojang/brigadier/tree/*.*",
        "com/mojang/brigadier/builder/*.*",
        "mchyper/bridge/TerrainGraph*.*",
        "mchyper/bridge/Warm*.*",
        "mchyper/bridge/Pages*.*",
        "mchyper/bridge/GameClasses*.*",
        "mchyper/bridge/Bridge*.*",
        "mchyper/bridge/NativeLib*.*",
        "mchyper/bridge/Rules*.*",
        "mchyper/bridge/Lanes*.*",
        "mchyper/bridge/Side*.*",
        "mchyper/bridge/TrackOps*.*",
        "mchyper/bridge/NbtChecked*.*",
        "mchyper/bridge/Shadow.report",
        "mchyper/bridge/Shadow.mismatch",
        "mchyper/bridge/ClimateTree.flatten",
        "mchyper/bridge/ClimateTree.walk",
        "mchyper/bridge/BiomeSampler.compile",
        "mchyper/bridge/Surfaces.noise",
        "mchyper/bridge/Surfaces.shape",
        "mchyper/bridge/Surfaces.own",
        "mchyper/bridge/Terrain.probe",
        "mchyper/bridge/Terrain.compile",
        "mchyper/bridge/Terrain.check",
        "mchyper/bridge/Terrain$World.*",
        "mchyper/bridge/Light$Ops.*",
        "mchyper/bridge/Light.field",
        "mchyper/bridge/Light.method",
        "mchyper/bridge/Light.start",
        "mchyper/bridge/*.matchesStock",
        "mchyper/bridge/*.inflatesTo",
        "net/minecraft/*Hyper*.sampled",
        "net/minecraft/*Hyper*.verify",
        "net/minecraft/*HyperFill.check",
        "net/minecraft/*HyperFill.differs",
        "net/minecraft/*HyperSurface$Builder.*",
        "net/minecraft/*HyperSurface$World.*",
        "net/minecraft/*HyperSurface.check",
        "net/minecraft/*HyperNear.same",
        "net/minecraft/*HyperPack.same",
        "net/minecraft/*HyperSave.same",
        "net/minecraft/*HyperSave.keep",
        "net/minecraft/*HyperRecipes.same",
        "net/minecraft/*HyperLongs.same",
        "net/minecraft/*HyperPath.*",
        "net/minecraft/*HyperMind.*",
        "net/minecraft/*HyperSweep.*",
        "net/minecraft/*HyperSight.*",
        "net/minecraft/*HyperBlocks.*",
        "net/minecraft/*HyperPlaces.*",
        "net/minecraft/*HyperTick.build",
        "net/minecraft/*HyperTick.list",
        "net/minecraft/*HyperAround.learn",
        "net/minecraft/*HyperAround.hazard",
        "net/minecraft/*HyperAround.add",
        "net/minecraft/*HyperSpread.turns",
        "net/minecraft/*HyperSpread.of",
        "net/minecraft/*HyperSpread.learn"
    };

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
