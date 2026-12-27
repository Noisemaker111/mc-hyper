// Family "worldgen-chunks.biome-corner": the corner a block's biome comes from is picked in Blood (blood-dropin/zoom.blood); the game still looks
// the biome up there, in the way it always does.
package mchyper.patch;

import java.util.*;
import mchyper.bridge.Zooms;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class ZoomPatch extends FamilyPatch implements Opcodes {
    private static final String B = "net/minecraft/world/level/biome/", MANAGER = B + "BiomeManager", RANDOM = "net/minecraft/util/LinearCongruentialGenerator", POS = "net/minecraft/core/BlockPos", GET = "(L" + POS + ";)Lnet/minecraft/core/Holder;";
    private static final Map<String, String[][]> SHAPES = new HashMap<String, String[][]>();
    static {
        SHAPES.put(MANAGER, new String[][] { { "getBiome", GET, "5acb68f56d40d07d" }, { "getFiddledDistance", "(JIIIDDD)D", "949ed5739bcab9d8" }, { "getFiddle", "(J)D", "11d8380dcbdf76e1" } });
        SHAPES.put(RANDOM, new String[][] { { "next", "(JJ)J", "4bab323eb3b0d678" } });
        Zooms.PART.needed = SHAPES.size();
    }

    @Override public String id() { return Zooms.PART.id(); }

    @Override public boolean wants(String name, byte[] bytes) { return SHAPES.containsKey(name); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        try {
            for (String[] p : SHAPES.get(name)) {
                String why = Hooks.pinned(loader, in, name, p[0], p[1], Arrays.asList(p[2]));
                if (!why.isEmpty()) throw new Exception(why);
            }
            if (!name.equals(MANAGER)) { Zooms.PART.proved(name); return new ZipSwap.Result(in, "shape proved unchanged"); }
            ClassNode c = Hooks.node(in);
            MethodNode m = Hooks.method(c, "getBiome", GET);
            int at = m.maxLocals; // x, y, z less two, then the corner
            InsnList l = new InsnList();
            LabelNode go = new LabelNode();
            l.add(new VarInsnNode(ALOAD, 0));
            l.add(new FieldInsnNode(GETFIELD, MANAGER, "biomeZoomSeed", "J"));
            for (int k = 0; k < 3; k++) {
                l.add(new VarInsnNode(ALOAD, 1));
                l.add(new MethodInsnNode(INVOKEVIRTUAL, POS, new String[] { "getX", "getY", "getZ" }[k], "()I", false));
                l.add(new InsnNode(ICONST_2));
                l.add(new InsnNode(ISUB));
                l.add(new InsnNode(DUP));
                l.add(new VarInsnNode(ISTORE, at + k));
            }
            l.add(new MethodInsnNode(INVOKESTATIC, "mchyper/bridge/Zooms", "corner", "(JIII)I", false));
            l.add(new InsnNode(DUP));
            l.add(new VarInsnNode(ISTORE, at + 3));
            l.add(new JumpInsnNode(IFLT, go));
            l.add(new VarInsnNode(ALOAD, 0));
            l.add(new FieldInsnNode(GETFIELD, MANAGER, "noiseBiomeSource", "L" + MANAGER + "$NoiseBiomeSource;"));
            for (int k = 0; k < 3; k++) {
                l.add(new VarInsnNode(ILOAD, at + k));
                l.add(new InsnNode(ICONST_2));
                l.add(new InsnNode(ISHR));
                l.add(new VarInsnNode(ILOAD, at + 3));
                l.add(new InsnNode(ICONST_2 - k));
                l.add(new InsnNode(ISHR));
                l.add(new InsnNode(ICONST_1));
                l.add(new InsnNode(IAND));
                l.add(new InsnNode(IADD));
            }
            l.add(new MethodInsnNode(INVOKEINTERFACE, MANAGER + "$NoiseBiomeSource", "getNoiseBiome", "(III)Lnet/minecraft/core/Holder;", true));
            l.add(new InsnNode(ARETURN));
            l.add(go);
            l.add(new FrameNode(F_SAME, 0, null, 0, null));
            m.instructions.insert(l);
            m.maxLocals += 4;
            Zooms.PART.proved(name);
            ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
            c.accept(w);
            return new ZipSwap.Result(w.toByteArray(), "the corner a biome comes from is picked in Blood; shadow-verified at run time");
        } catch (Exception e) {
            String why = name.substring(name.lastIndexOf('/') + 1) + ": " + e.getMessage();
            Zooms.PART.refuse(why);
            return new ZipSwap.Result(null, why);
        }
    }
}
