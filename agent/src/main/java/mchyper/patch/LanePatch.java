// Families "worldgen-chunks.surface-lane" and "worldgen-chunks.carver-lane": the worker that finishes a chunk's terrain goes on with its surface and its
// caves (bridge/Lanes). What mods put into the steps moves with them.
package mchyper.patch;

import mchyper.bridge.Lanes;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class LanePatch extends FamilyPatch implements Opcodes {
    private static final String TASKS = "net/minecraft/world/level/chunk/status/ChunkStatusTasks", LANES = "mchyper/bridge/Lanes", FUTURE = "Ljava/util/concurrent/CompletableFuture;", O = "Ljava/lang/Object;",
        RANDOM = "net/minecraft/world/level/levelgen/RandomSupport", LOOKUP = "java/lang/invoke/MethodHandles$Lookup";

    @Override public String id() { return Lanes.SHADOW.id; }

    @Override public boolean leansOn(String name) { return wants(name, null); }

    @Override public boolean wants(String name, byte[] bytes) { return Shared.family(name) || Shared.locks(name); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        if (Shared.locks(name)) {
            byte[] b = Shared.lock(name, in);
            return new ZipSwap.Result(b, b == null ? "not the code that was read" : "one chunk at a time: it keeps heights in the chunks beside it");
        }
        if (name.equals(Shared.GENERATOR)) return seed(name, in);
        Shared.keep(name, in);
        if (!name.equals(TASKS)) return null;
        ClassNode c = Hooks.node(in);
        MethodNode m = step(c, "generateSurface"), fill = step(c, "generateNoise");
        if (m == null || fill == null) {
            String why = "another " + (m == null ? "surface" : "terrain") + " step";
            Lanes.refuse(why);
            return new ZipSwap.Result(null, why);
        }
        MethodNode carve = step(c, "generateCarvers"), pass = step(c, "passThrough");
        moved(c, m, "surface");
        if (carve != null && pass != null) {
            moved(c, carve, "carvers");
            LabelNode no = new LabelNode();
            InsnList l = new InsnList();
            l.add(new VarInsnNode(ALOAD, 1));
            l.add(new VarInsnNode(ALOAD, 3));
            l.add(new MethodInsnNode(INVOKESTATIC, LANES, "owes", "(" + O + O + ")Z", false));
            l.add(new JumpInsnNode(IFEQ, no));
            l.add(new MethodInsnNode(INVOKESTATIC, RANDOM, "generateUniqueSeed", "()J", false));
            l.add(new InsnNode(POP2));
            l.add(no);
            l.add(new FrameNode(F_SAME, 0, null, 0, null));
            pass.instructions.insert(l);
        }
        for (AbstractInsnNode i : fill.instructions.toArray()) if (i.getOpcode() == ARETURN) {
            InsnList l = new InsnList();
            for (int k = 0; k < 3; k++) l.add(new VarInsnNode(ALOAD, k));
            l.add(new MethodInsnNode(INVOKESTATIC, LANES, "filled", "(" + FUTURE + O + O + O + ")" + FUTURE, false));
            fill.instructions.insertBefore(i, l);
        }
        ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
        c.accept(w);
        return new ZipSwap.Result(w.toByteArray(), "surface and caves are done where the terrain is made, once the code in them is found to share nothing");
    }

    /** The one number the cave step takes and never uses (Lanes.ahead). Without it here the cave step stays in the queue. */
    private static ZipSwap.Result seed(String name, byte[] in) {
        ClassNode c = Hooks.node(in);
        int n = 0;
        for (MethodNode m : c.methods) for (AbstractInsnNode i : m.instructions.toArray()) {
            if (!(i instanceof MethodInsnNode) || !((MethodInsnNode) i).owner.equals(RANDOM) || !((MethodInsnNode) i).name.equals("generateUniqueSeed") || !m.name.startsWith("applyCarvers")) continue;
            AbstractInsnNode to = i.getNext();
            if (!(to instanceof MethodInsnNode) || !((MethodInsnNode) to).owner.endsWith("/LegacyRandomSource")) continue;
            m.instructions.set(i, new MethodInsnNode(INVOKESTATIC, name, "mchyper$seed", "()J", false));
            n++;
        }
        if (n != 1) { Shared.keep(name, in); return null; } // patch/Shared.carvers says so
        MethodNode s = new MethodNode(ASM9, ACC_PRIVATE | ACC_STATIC | ACC_SYNTHETIC, "mchyper$seed", "()J", null, null);
        Label own = new Label();
        s.visitMethodInsn(INVOKESTATIC, LANES, "ahead", "()Z", false);
        s.visitJumpInsn(IFEQ, own);
        s.visitInsn(LCONST_0);
        s.visitInsn(LRETURN);
        s.visitLabel(own);
        s.visitFrame(F_SAME, 0, null, 0, null);
        s.visitMethodInsn(INVOKESTATIC, RANDOM, "generateUniqueSeed", "()J", false);
        s.visitInsn(LRETURN);
        c.methods.add(s);
        ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
        c.accept(w);
        byte[] out = w.toByteArray();
        Shared.keep(name, out);
        return new ZipSwap.Result(out, "the cave step can run ahead of its turn without taking its number early");
    }

    /** The step's own code as {@code mchyper$name}; the step calls that and tells {@code Lanes.name}. */
    private static void moved(ClassNode c, MethodNode m, String name) {
        MethodNode own = new MethodNode(ASM9, ACC_PRIVATE | ACC_STATIC | ACC_SYNTHETIC, "mchyper$" + name, m.desc, null, null);
        m.accept(own);
        own.visibleAnnotations = null;
        c.methods.add(own);
        m.instructions = new InsnList();
        m.tryCatchBlocks.clear();
        m.localVariables = null;
        m.visitMethodInsn(INVOKESTATIC, "java/lang/invoke/MethodHandles", "lookup", "()L" + LOOKUP + ";", false);
        for (int k = 0; k < 2; k++) for (int i = 0; i < 4; i++) m.visitVarInsn(ALOAD, i);
        m.visitMethodInsn(INVOKESTATIC, TASKS, own.name, own.desc, (c.access & ACC_INTERFACE) != 0);
        m.visitMethodInsn(INVOKESTATIC, LANES, name, "(L" + LOOKUP + ";" + O + O + O + O + FUTURE + ")" + FUTURE, false);
        m.visitInsn(ARETURN);
    }

    /** One of the game's step methods: (context, step, chunks around, chunk) to a future. */
    private static MethodNode step(ClassNode c, String name) {
        MethodNode f = null;
        for (MethodNode x : c.methods) if (x.name.equals(name)) f = f == null ? x : null;
        return f == null || (f.access & ACC_STATIC) == 0 || !f.desc.endsWith(")" + FUTURE) || Type.getArgumentTypes(f.desc).length != 4 ? null : f;
    }
}
