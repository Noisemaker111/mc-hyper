// Family "worldgen-chunks.surface-lane": the worker that finishes a chunk's terrain goes on with its surface (bridge/Lanes). What mods put into the
// step moves with it.
package mchyper.patch;

import mchyper.bridge.Lanes;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class LanePatch extends FamilyPatch implements Opcodes {
    private static final String TASKS = "net/minecraft/world/level/chunk/status/ChunkStatusTasks", LANES = "mchyper/bridge/Lanes", FUTURE = "Ljava/util/concurrent/CompletableFuture;", O = "Ljava/lang/Object;",
        LOOKUP = "java/lang/invoke/MethodHandles$Lookup";

    @Override public String id() { return Lanes.SHADOW.id; }

    @Override public boolean leansOn(String name) { return wants(name, null); }

    @Override public boolean wants(String name, byte[] bytes) { return Shared.family(name) || Shared.locks(name); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        if (Shared.locks(name)) {
            byte[] b = Shared.lock(name, in);
            return new ZipSwap.Result(b, b == null ? "not the code that was read" : "one chunk at a time: it keeps heights in the chunks beside it");
        }
        Shared.keep(name, in);
        if (!name.equals(TASKS)) return null;
        ClassNode c = Hooks.node(in);
        MethodNode m = step(c, "generateSurface"), fill = step(c, "generateNoise");
        if (m == null || fill == null) {
            String why = "another " + (m == null ? "surface" : "terrain") + " step";
            Lanes.refuse(why);
            return new ZipSwap.Result(null, why);
        }
        MethodNode own = new MethodNode(ASM9, ACC_PRIVATE | ACC_STATIC | ACC_SYNTHETIC, "mchyper$surface", m.desc, null, null);
        m.accept(own);
        own.visibleAnnotations = null;
        c.methods.add(own);
        for (AbstractInsnNode i : fill.instructions.toArray()) if (i.getOpcode() == ARETURN) {
            InsnList l = new InsnList();
            for (int k = 0; k < 3; k++) l.add(new VarInsnNode(ALOAD, k));
            l.add(new MethodInsnNode(INVOKESTATIC, LANES, "filled", "(" + FUTURE + O + O + O + ")" + FUTURE, false));
            fill.instructions.insertBefore(i, l);
        }
        m.instructions = new InsnList();
        m.tryCatchBlocks.clear();
        m.localVariables = null;
        m.visitMethodInsn(INVOKESTATIC, "java/lang/invoke/MethodHandles", "lookup", "()L" + LOOKUP + ";", false);
        for (int k = 0; k < 2; k++) for (int i = 0; i < 4; i++) m.visitVarInsn(ALOAD, i);
        m.visitMethodInsn(INVOKESTATIC, TASKS, own.name, own.desc, (c.access & ACC_INTERFACE) != 0);
        m.visitMethodInsn(INVOKESTATIC, LANES, "surface", "(L" + LOOKUP + ";" + O + O + O + O + FUTURE + ")" + FUTURE, false);
        m.visitInsn(ARETURN);
        ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
        c.accept(w);
        return new ZipSwap.Result(w.toByteArray(), "the surface is done where the terrain is made, once the code in it is found to share nothing");
    }

    /** One of the game's step methods: (context, step, chunks around, chunk) to a future. */
    private static MethodNode step(ClassNode c, String name) {
        MethodNode f = null;
        for (MethodNode x : c.methods) if (x.name.equals(name)) f = f == null ? x : null;
        return f == null || (f.access & ACC_STATIC) == 0 || !f.desc.endsWith(")" + FUTURE) || Type.getArgumentTypes(f.desc).length != 4 ? null : f;
    }
}
