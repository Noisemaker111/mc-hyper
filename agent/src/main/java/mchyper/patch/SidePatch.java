// Family "worldgen-chunks.features-beside": the features step of chunks that cannot touch each other, at the same time (bridge/Side, patch/Shared).
package mchyper.patch;

import mchyper.bridge.Side;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

/**
 * Four of the game's steps are sent through {@code Side.step}, and three calls ask first whether they have to take turns: a placed feature (what decides
 * where), a configured feature (what is placed) and a structure's piece of a chunk. The answer for a feature is kept in the feature.
 */
public final class SidePatch extends FamilyPatch implements Opcodes {
    private static final String TASKS = "net/minecraft/world/level/chunk/status/ChunkStatusTasks", GEN = "net/minecraft/world/level/levelgen/", PLACED = GEN + "placement/PlacedFeature", CONFIGURED = GEN + "feature/ConfiguredFeature",
        START = GEN + "structure/StructureStart", SIDE = "mchyper/bridge/Side", O = "Ljava/lang/Object;", FUTURE = "Ljava/util/concurrent/CompletableFuture;", LOOKUP = "java/lang/invoke/MethodHandles$Lookup", KEPT = "mchyper$beside";

    @Override public String id() { return Side.SHADOW.id; }

    @Override public boolean wants(String name, byte[] bytes) { return Shared.side(name) || name.equals(START); }

    @Override public boolean leansOn(String name) { return wants(name, null); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        if (Shared.side(name)) Shared.keep(name, in);
        if (name.equals(TASKS)) return steps(name, in);
        if (name.equals(PLACED)) return turns(name, in, "placeWithContext", true);
        if (name.equals(CONFIGURED)) return turns(name, in, "place", true);
        if (name.equals(START)) return turns(name, in, "placeInChunk", false);
        return null;
    }

    private static MethodNode only(ClassNode c, String name) {
        MethodNode f = null;
        for (MethodNode x : c.methods) if (x.name.equals(name)) { if (f != null) return null; f = x; }
        return f;
    }

    /** The method's own code as {@code to}; the method itself is emptied. */
    private static MethodNode aside(ClassNode c, MethodNode m, String to) {
        MethodNode own = new MethodNode(ASM9, ACC_PRIVATE | m.access & ACC_STATIC | ACC_SYNTHETIC, to, m.desc, null, null);
        m.accept(own);
        own.visibleAnnotations = null;
        own.invisibleAnnotations = null;
        c.methods.add(own);
        m.instructions = new InsnList();
        m.tryCatchBlocks.clear();
        m.localVariables = null;
        return own;
    }

    private static ZipSwap.Result steps(String name, byte[] in) {
        ClassNode c = Hooks.node(in);
        String[] all = { "generateFeatures", "initializeLight", "generateSpawn", "generateStructureStarts" };
        for (String s : all) {
            MethodNode m = only(c, s);
            if (m == null || (m.access & ACC_STATIC) == 0 || !m.desc.endsWith(")" + FUTURE) || Type.getArgumentTypes(m.desc).length != 4) {
                Side.refuse("another " + s + " step");
                return new ZipSwap.Result(null, "another " + s + " step");
            }
        }
        for (String s : all) {
            MethodNode m = only(c, s);
            aside(c, m, "mchyper$side$" + s);
            m.visitLdcInsn(s);
            m.visitMethodInsn(INVOKESTATIC, "java/lang/invoke/MethodHandles", "lookup", "()L" + LOOKUP + ";", false);
            for (int i = 0; i < 4; i++) m.visitVarInsn(ALOAD, i);
            m.visitMethodInsn(INVOKESTATIC, SIDE, "step", "(Ljava/lang/String;L" + LOOKUP + ";" + O + O + O + O + ")" + FUTURE, false);
            m.visitInsn(ARETURN);
        }
        ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
        c.accept(w);
        Shared.keep(name, w.toByteArray());
        return new ZipSwap.Result(w.toByteArray(), "features of chunks that cannot touch each other run at the same time");
    }

    private static ZipSwap.Result turns(String name, byte[] in, String method, boolean ask) {
        ClassNode c = Hooks.node(in);
        MethodNode m = only(c, method);
        if (m == null || (m.access & ACC_STATIC) != 0) {
            Side.refuse(name + " has another " + method);
            return new ZipSwap.Result(null, "another " + method);
        }
        MethodNode own = aside(c, m, "mchyper$own$" + method);
        Type[] args = Type.getArgumentTypes(m.desc);
        Type back = Type.getReturnType(m.desc);
        int locals = 1;
        for (Type t : args) locals += t.getSize();
        Label plain = new Label(), from = new Label(), to = new Label(), thrown = new Label();
        if (ask) {
            c.fields.add(new FieldNode(ACC_PRIVATE | ACC_TRANSIENT | ACC_SYNTHETIC, KEPT, "I", null, null));
            Label known = new Label();
            m.visitVarInsn(ALOAD, 0);
            m.visitFieldInsn(GETFIELD, name, KEPT, "I");
            m.visitInsn(ICONST_1);
            m.visitJumpInsn(IF_ICMPEQ, plain);
            m.visitMethodInsn(INVOKESTATIC, SIDE, "beside", "()Z", false);
            m.visitJumpInsn(IFEQ, plain);
            m.visitVarInsn(ALOAD, 0);
            m.visitFieldInsn(GETFIELD, name, KEPT, "I");
            m.visitJumpInsn(IFNE, known);
            m.visitVarInsn(ALOAD, 0);
            m.visitVarInsn(ALOAD, 0);
            m.visitMethodInsn(INVOKESTATIC, SIDE, "judge", "(" + O + ")I", false);
            m.visitFieldInsn(PUTFIELD, name, KEPT, "I");
            m.visitVarInsn(ALOAD, 0);
            m.visitFieldInsn(GETFIELD, name, KEPT, "I");
            m.visitInsn(ICONST_1);
            m.visitJumpInsn(IF_ICMPEQ, plain);
            m.visitLabel(known);
            m.visitFrame(F_SAME, 0, null, 0, null);
        } else {
            m.visitMethodInsn(INVOKESTATIC, SIDE, "beside", "()Z", false);
            m.visitJumpInsn(IFEQ, plain);
        }
        m.visitMethodInsn(INVOKESTATIC, SIDE, "take", "()V", false);
        m.visitTryCatchBlock(from, to, thrown, null);
        m.visitLabel(from);
        call(m, name, own, args);
        m.visitLabel(to);
        m.visitMethodInsn(INVOKESTATIC, SIDE, "give", "()V", false);
        m.visitInsn(back.getOpcode(IRETURN));
        m.visitLabel(thrown);
        m.visitFrame(F_SAME1, 0, null, 1, new Object[] { "java/lang/Throwable" });
        m.visitMethodInsn(INVOKESTATIC, SIDE, "give", "()V", false);
        m.visitInsn(ATHROW);
        m.visitLabel(plain);
        m.visitFrame(F_SAME, 0, null, 0, null);
        call(m, name, own, args);
        m.visitInsn(back.getOpcode(IRETURN));
        m.maxLocals = locals;
        ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
        c.accept(w);
        if (Shared.side(name)) Shared.keep(name, w.toByteArray());
        return new ZipSwap.Result(w.toByteArray(), "asks whether it takes turns");
    }

    private static void call(MethodNode m, String name, MethodNode own, Type[] args) {
        m.visitVarInsn(ALOAD, 0);
        int at = 1;
        for (Type t : args) { m.visitVarInsn(t.getOpcode(ILOAD), at); at += t.getSize(); }
        m.visitMethodInsn(INVOKESPECIAL, name, own.name, own.desc, false);
    }
}
