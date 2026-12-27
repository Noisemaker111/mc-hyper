// Family "mob-spawn.place-check": whether a creature picked to spawn may appear at a place, with the cheap look first and the list it was picked from used once more (src/game/.../HyperSpawn).
// No Blood: what is left is the game's own calls on Java objects. A mod that listens for the list of creatures still hears every question.
package mchyper.patch;

import java.util.*;
import mchyper.bridge.Spawns;
import mchyper.map.ShapeHash;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class SpawnPatch extends FamilyPatch implements Opcodes {
    private static final String N = "net/minecraft/", W = N + "world/", L = W + "level/", SPAWNER = L + "NaturalSpawner", OURS = L + "HyperSpawn", GENERATOR = L + "chunk/ChunkGenerator", HOOKS = "net/neoforged/neoforge/event/EventHooks",
        POS = "L" + N + "core/BlockPos;", KIND = "L" + W + "entity/MobCategory;", LIST = "L" + N + "util/random/WeightedRandomList;", DATA = "L" + L + "biome/MobSpawnSettings$SpawnerData;", BIOME = "L" + N + "core/Holder;",
        PLACE = "(L" + N + "server/level/ServerLevel;L" + L + "StructureManager;L" + GENERATOR + ";" + KIND, MOBS = PLACE + POS + BIOME + ")" + LIST, MAY = PLACE + DATA + POS + ")Z", POTENTIAL = "(L" + L + "LevelAccessor;" + KIND + POS + LIST + ")" + LIST,
        VALID = "(L" + N + "server/level/ServerLevel;" + KIND + "L" + L + "StructureManager;L" + GENERATOR + ";" + DATA + "L" + N + "core/BlockPos$MutableBlockPos;D)Z", STANDS = "(L" + W + "entity/EntityType;L" + L + "LevelReader;" + POS + ")Z";
    /** Class to "name descriptor hash" of the methods that must be the game's own. */
    private static final Map<String, String[]> SHAPES = new HashMap<String, String[]>();
    static {
        SHAPES.put(SPAWNER, new String[] { "canSpawnMobAt " + MAY + " 884e9f7fcbf4b77f", "mobsAt " + MOBS + " 17ec2707dc5fb797", "isValidSpawnPostitionForType " + VALID + " 3d502b3994c8e4fc",
            "getRandomSpawnMobAt " + PLACE + "L" + N + "util/RandomSource;" + POS + ")Ljava/util/Optional; a8ed66ddbd1b18dc" });
        SHAPES.put(GENERATOR, new String[] { "getMobsAt (" + BIOME + "L" + L + "StructureManager;" + KIND + POS + ")" + LIST + " 95028cf666a54357" });
        Spawns.PART.needed = SHAPES.size();
    }

    @Override public String id() { return Spawns.PART.id(); }

    @Override public boolean wants(String name, byte[] bytes) { return SHAPES.containsKey(name); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        try {
            for (String one : SHAPES.get(name)) {
                String[] p = one.split(" ");
                String why = Hooks.pinned(loader, in, name, p[0], p[1], p[2]);
                if (!why.isEmpty()) throw new Exception(why);
            }
            if (name.equals(GENERATOR)) { Spawns.PART.proved(name); return new ZipSwap.Result(in, "shape proved unchanged"); }
            byte[] hooks = Hooks.original(loader, HOOKS);
            if (hooks == null || !"00da9b0e2dbf4013".equals(ShapeHash.ofMethod(hooks, "getPotentialSpawns", POTENTIAL))) throw new Exception("mods are asked for their creatures another way");
            ClassNode c = Hooks.node(in);
            swap(c, "mobsAt", MOBS, HOOKS, "getPotentialSpawns", POTENTIAL, "potential", 2);
            swap(c, "isValidSpawnPostitionForType", VALID, SPAWNER, "canSpawnMobAt", MAY, "may", 1);
            swap(c, "isValidSpawnPostitionForType", VALID, W + "entity/SpawnPlacements", "isSpawnPositionOk", STANDS, "stands", 1);
            for (MethodNode m : c.methods) if (m.name.equals("mobsAt") || m.name.equals("canSpawnMobAt")) m.access = m.access & ~ACC_PRIVATE | ACC_PUBLIC;
            AroundPatch.define(c, "HyperSpawn", null);
            ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
            c.accept(w);
            Spawns.PART.proved(name);
            return new ZipSwap.Result(w.toByteArray(), "a creature's footing is looked at before its place's creatures are listed again; shadow-verified at run time");
        } catch (Exception e) {
            String why = name.substring(name.lastIndexOf('/') + 1) + ": " + e.getMessage();
            Spawns.PART.refuse(why);
            return new ZipSwap.Result(null, why);
        }
    }

    /** Sends a method's calls of one static method to ours of the same arguments. */
    private static void swap(ClassNode c, String in, String desc, String owner, String name, String of, String to, int times) throws Exception {
        int n = 0;
        for (AbstractInsnNode i : Hooks.method(c, in, desc).instructions) if (i.getOpcode() == INVOKESTATIC && ((MethodInsnNode) i).owner.equals(owner) && ((MethodInsnNode) i).name.equals(name) && ((MethodInsnNode) i).desc.equals(of)) {
            ((MethodInsnNode) i).owner = OURS;
            ((MethodInsnNode) i).name = to;
            ((MethodInsnNode) i).itf = false;
            n++;
        }
        if (n != times) throw new Exception(in + " asks " + name + " " + n + " times");
    }
}
