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
        "com/mojang/serialization/*.*",
        "com/mojang/brigadier/*.*",
        "com/google/gson/*.*",
        "com/google/common/reflect/*.*",
        "com/google/common/io/*.*",
        "com/electronwill/nightconfig/*.*",
        "com/fasterxml/jackson/*.*",
        "org/yaml/*.*",
        "org/apache/logging/*.*",
        "org/slf4j/*.*",
        "org/apache/commons/*.*",
        "org/apache/maven/*.*",
        "org/jline/*.*",
        "joptsimple/*.*",
        "cpw/mods/niofs/*.*",
        "cpw/mods/cl/*.*",
        "cpw/mods/jarhandling/*.*",
        "net/minecrell/terminalconsole/*.*",
        "net/minecraft/server/packs/*.*",
        "net/minecraft/resources/RegistryDataLoader*.*",
        "net/minecraft/resources/HolderSetCodec*.*",
        "net/minecraft/resources/RegistryOps*.*",
        "net/minecraft/resources/RegistryFixedCodec*.*",
        "net/minecraft/tags/TagLoader*.*",
        "net/minecraft/advancements/*.*",
        "net/minecraft/commands/*.*",
        "net/minecraft/util/datafix/*.*",
        "net/minecraft/data/*.*",
        "net/minecraft/world/level/storage/loot/*.*",
        "net/minecraft/world/level/storage/LevelStorageSource*.*",
        "net/minecraft/core/registries/*.*",
        "net/minecraft/world/item/crafting/RecipeManager*.*",
        "*Serializer*.*",
        "net/minecraft/network/chat/*.*",
        "net/minecraft/locale/*.*",
        "net/minecraft/stats/*.*",
        "net/minecraft/world/level/levelgen/DensityFunctions*.*",
        "net/minecraft/world/level/levelgen/NoiseChunk*.*",
        "net/minecraft/world/level/levelgen/NoiseGeneratorSettings*.*",
        "net/minecraft/world/level/levelgen/NoiseRouterData*.*",
        "net/minecraft/world/level/levelgen/presets/*.*",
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
        "net/minecraft/world/level/material/FlowingFluid.getSpread",
        "net/neoforged/neoforge/registries/*.*",
        "net/neoforged/neoforge/data/*.*",
        "net/neoforged/neoforge/common/crafting/*.*",
        "net/neoforged/neoforge/common/conditions/*.*",
        "net/neoforged/neoforge/common/loot/*.*",
        "net/neoforged/neoforge/common/ModConfigSpec*.*",
        "net/neoforged/neoforge/server/command/*.*",
        "net/neoforged/neoforge/network/registration/*.*",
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
        "mchyper/bridge/BiomeSampler.check",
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
        "mchyper/bridge/*.define",
        "mchyper/bridge/*.prove*",
        "*Hyper*.sampled",
        "*Hyper*.verify",
        "*HyperFill.check",
        "*HyperFill.differs",
        "*HyperSurface$Builder.*",
        "*HyperSurface$World.*",
        "*HyperSurface.check",
        "*HyperNear.same",
        "*HyperPack.same",
        "*HyperSave.same",
        "*HyperSave.keep",
        "*HyperRecipes.same",
        "*HyperLongs.same",
        "*HyperPath.*",
        "*HyperMind.*",
        "*HyperSweep.*",
        "*HyperSight.*",
        "*HyperBlocks.*",
        "*HyperPlaces.*",
        "*HyperTick.build",
        "*HyperTick.list",
        "*HyperAround.learn",
        "*HyperAround.hazard",
        "*HyperAround.add",
        "*HyperSpread.turns",
        "*HyperSpread.of",
        "*HyperSpread.learn"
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
