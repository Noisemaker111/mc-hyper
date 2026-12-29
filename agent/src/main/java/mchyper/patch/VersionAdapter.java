// Detects Minecraft era (1.12.2, 1.20.1, 1.21.1) and mapping (Mojang, Intermediary, SRG/MCP) automatically from loaded classes.
// Provides thin version-adapter metadata so structural patches run from one identical jar across Forge, NeoForge, and Fabric.
package mchyper.patch;

import mchyper.agent.Log;

public final class VersionAdapter {
    public enum Era { UNKNOWN, MC_1_12, MC_1_20_PLUS }
    public enum Mapping { UNKNOWN, MOJANG, INTERMEDIARY, LEGACY_MCP_SRG }

    private static volatile Era era = Era.UNKNOWN;
    private static volatile Mapping mapping = Mapping.UNKNOWN;

    private VersionAdapter() {}

    public static Era era() { return era; }
    public static Mapping mapping() { return mapping; }

    /** Observes each loaded class name (cheap prefix checks) to classify era and mapping automatically. */
    public static void observe(String internalName) {
        if (internalName == null) return;
        if (era == Era.UNKNOWN) {
            if (internalName.equals("net/minecraft/util/math/AxisAlignedBB")
                || internalName.equals("net/minecraft/entity/Entity")
                || internalName.equals("net/minecraft/world/chunk/storage/ExtendedBlockStorage")
                || internalName.equals("net/minecraft/entity/EntityTrackerEntry")) {
                era = Era.MC_1_12;
                mapping = Mapping.LEGACY_MCP_SRG;
                Log.info("version adapter: detected Minecraft 1.12.x (Forge/LaunchWrapper legacy mapping)");
            } else if (internalName.startsWith("net/minecraft/class_")) {
                era = Era.MC_1_20_PLUS;
                mapping = Mapping.INTERMEDIARY;
                Log.info("version adapter: detected Minecraft 1.20+ (Fabric Intermediary mapping)");
            } else if (internalName.equals("net/minecraft/world/phys/AABB")
                || internalName.equals("net/minecraft/world/level/BlockCollisions")
                || internalName.equals("net/minecraft/world/level/biome/BiomeManager")) {
                era = Era.MC_1_20_PLUS;
                mapping = Mapping.MOJANG;
                Log.info("version adapter: detected Minecraft 1.20+ (Mojang/NeoForge/Forge mapping)");
            }
        }
    }

    /** True when the given ClassNode uses SRG obfuscated member names (Forge 1.20.1 `m_12345_` / `f_12345_`). */
    public static boolean isSrgClass(org.objectweb.asm.tree.ClassNode c) {
        if (c == null) return false;
        for (org.objectweb.asm.tree.MethodNode m : c.methods) {
            if (m.name.startsWith("m_") && m.name.endsWith("_") && m.name.length() > 4) {
                mapping = Mapping.LEGACY_MCP_SRG;
                return true;
            }
        }
        for (org.objectweb.asm.tree.FieldNode f : c.fields) {
            if (f.name.startsWith("f_") && f.name.endsWith("_") && f.name.length() > 4) {
                mapping = Mapping.LEGACY_MCP_SRG;
                return true;
            }
        }
        return false;
    }

    /** True when the class name is a candidate for Minecraft game classes (any era/mapping, plus test fixtures). */
    public static boolean isGameClass(String internalName) {
        return internalName.startsWith("net/minecraft/") || internalName.startsWith("mchyper/test/fixture/");
    }

    /** True when the class is an AABB / AxisAlignedBB candidate in any supported version/mapping. */
    public static boolean isAabbCandidate(String internalName) {
        return internalName.equals("net/minecraft/world/phys/AABB")
            || internalName.equals("net/minecraft/util/math/AxisAlignedBB")
            || internalName.equals("net/minecraft/class_238");
    }

    /** True when the class is a BiomeManager / LCG candidate in any supported version/mapping. */
    public static boolean isBiomeZoomCandidate(String internalName) {
        return internalName.equals("net/minecraft/world/level/biome/BiomeManager")
            || internalName.equals("net/minecraft/util/LinearCongruentialGenerator")
            || internalName.equals("net/minecraft/class_4543")
            || internalName.equals("net/minecraft/class_4766")
            || internalName.startsWith("mchyper/test/fixture/Zoom");
    }

    /** True when the class is a BlockCollisions / Cursor3D / PalettedContainer candidate in any supported version/mapping. */
    public static boolean isCollisionCandidate(String internalName) {
        return internalName.equals("net/minecraft/world/level/BlockCollisions")
            || internalName.equals("net/minecraft/core/Cursor3D")
            || internalName.equals("net/minecraft/world/level/chunk/LevelChunk")
            || internalName.equals("net/minecraft/world/level/chunk/LevelChunkSection")
            || internalName.equals("net/minecraft/world/level/chunk/PalettedContainer")
            || internalName.equals("net/minecraft/class_5329")
            || internalName.equals("net/minecraft/class_3980")
            || internalName.equals("net/minecraft/class_2841")
            || internalName.startsWith("mchyper/test/fixture/Collide");
    }
}
