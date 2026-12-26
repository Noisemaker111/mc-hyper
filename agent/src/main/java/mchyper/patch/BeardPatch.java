// Part of "worldgen-chunks.terrain": the game's structure density can be asked for one block directly, and only where a structure reaches (bridge/Terrain.beard).
package mchyper.patch;

import java.util.*;
import mchyper.bridge.Terrain;
import mchyper.map.ShapeHash;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class BeardPatch extends FamilyPatch {
    private static final String LEVELGEN = "net/minecraft/world/level/levelgen/", BEARD = LEVELGEN + "Beardifier", CONTEXT = LEVELGEN + "DensityFunction$FunctionContext", POINT = LEVELGEN + "DensityFunction$SinglePointContext",
        COMPUTE = "(L" + CONTEXT + ";)D", ASK = "mchyper/bridge/Beard";
    /** The formula: past 12 blocks from every piece and junction it is exactly 0. NeoForge ships its own build of one of them, with the same sums. */
    private static final String[][] PINS = {{"compute", COMPUTE, "8987955dbbcd656c"}, {"getBuryContribution", "(DDD)D", "23c33656f96e67ad"}, {"getBeardContribution", "(IIII)D", "e5e8f621c177b93e 7365eba47c193a19"}, {"isInKernelRange", "(I)Z", "68184edf432dcf10"}};

    @Override public String id() { return Terrain.ID; }

    @Override public boolean wants(String name, byte[] bytes) { return name.equals(BEARD); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] bytes) {
        byte[] jar = Hooks.original(loader, name);
        if (jar == null) return new ZipSwap.Result(null, "every block is asked: the original is not at hand");
        ClassNode stock = Hooks.node(jar), now = Hooks.node(bytes);
        String why = Hooks.reached(bytes, now, "compute", COMPUTE);
        // a mod that wraps the method leaves the game's own under another name
        MethodNode own = null;
        for (MethodNode m : now.methods) if (m.desc.equals(COMPUTE) && (m.name.equals("compute") || m.name.startsWith("compute$mixinextras$wrapped$")))
            for (AbstractInsnNode i : m.instructions) if (i instanceof FieldInsnNode && ((FieldInsnNode) i).name.equals("junctionIterator")) { own = m; break; }
        if (own == null) return new ZipSwap.Result(null, "every block is asked: compute is not the game's");
        for (Iterator<MethodNode> it = now.methods.iterator(); it.hasNext(); ) { MethodNode m = it.next(); if (m != own && m.name.equals("compute") && m.desc.equals(COMPUTE)) it.remove(); }
        own.name = "compute";
        for (String[] p : PINS) {
            String h = String.valueOf(ShapeHash.ofMethod(jar, p[0], p[1])), more = p[2].contains(h) ? Hooks.check(bytes, now, stock, p[0], p[1], false) : p[0] + " differs (" + h + ")";
            if (!more.isEmpty() && !why.contains(more)) why += (why.isEmpty() ? "" : "; ") + more;
        }
        if (!why.isEmpty()) return new ZipSwap.Result(null, "every block is asked: " + why);
        ClassNode c = new ClassNode();
        new ClassReader(bytes).accept(c, 0);
        c.interfaces.add(ASK);
        MethodNode m = new MethodNode(Opcodes.ASM9, Opcodes.ACC_PUBLIC | Opcodes.ACC_SYNTHETIC, "mchyper$at", "(III)D", null, null);
        m.visitVarInsn(Opcodes.ALOAD, 0);
        m.visitTypeInsn(Opcodes.NEW, POINT);
        m.visitInsn(Opcodes.DUP);
        for (int i = 1; i < 4; i++) m.visitVarInsn(Opcodes.ILOAD, i);
        m.visitMethodInsn(Opcodes.INVOKESPECIAL, POINT, "<init>", "(III)V", false);
        m.visitMethodInsn(Opcodes.INVOKEVIRTUAL, BEARD, "compute", COMPUTE, false);
        m.visitInsn(Opcodes.DRETURN);
        m.visitMaxs(6, 4);
        c.methods.add(m);
        ClassWriter w = new ClassWriter(0);
        c.accept(w);
        return new ZipSwap.Result(w.toByteArray(), "only blocks within a structure's reach are asked how much it presses on them");
    }
}
