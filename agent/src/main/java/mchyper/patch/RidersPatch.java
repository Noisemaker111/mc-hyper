// Family "entity-tick.riders": the game lists an entity's riders by building a Java stream, once per entity and player in every tracking sweep, and almost no entity has riders.
package mchyper.patch;

import java.util.*;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

/**
 * No Blood: with no riders the answer is an empty iterator, given before any stream is built. Recognised by shape, not name: a
 * private method that returns `this.list.stream().flatMap(..)` and nothing else, and the lambda that returns that method's
 * iterator. The list is read when the iterator is asked for, as in the game, so a rider added in between is still seen. A mixin
 * that touched either body changes the shape and keeps the class stock.
 */
public final class RidersPatch extends FamilyPatch {
    private static final String STREAM = "java/util/stream/Stream";

    @Override public String id() { return "entity-tick.riders"; }

    @Override public long needs() { return mchyper.bridge.Classes.RIDERS; }

    @Override public boolean wants(String name, byte[] bytes) {
        return NbtPatch.contains(bytes, "flatMap") && NbtPatch.contains(bytes, "()Ljava/lang/Iterable;") && NbtPatch.contains(bytes, "()Ljava/util/Iterator;");
    }

    private static AbstractInsnNode[] code(MethodNode m) {
        List<AbstractInsnNode> out = new ArrayList<AbstractInsnNode>();
        for (AbstractInsnNode i : m.instructions.toArray()) if (i.getOpcode() >= 0) out.add(i);
        return out.toArray(new AbstractInsnNode[0]);
    }

    private static boolean ops(AbstractInsnNode[] c, int... want) {
        if (c.length != want.length) return false;
        for (int i = 0; i < want.length; i++) if (c[i].getOpcode() != want[i]) return false;
        return true;
    }

    private static boolean calls(AbstractInsnNode i, String owner, String name) {
        return i instanceof MethodInsnNode && ((MethodInsnNode) i).name.equals(name) && (owner == null || ((MethodInsnNode) i).owner.equals(owner));
    }

    @Override public ZipSwap.Result apply(ClassLoader loader, String owner, byte[] in) {
        ClassReader r = new ClassReader(in);
        ClassNode c = new ClassNode();
        r.accept(c, 0);
        MethodNode stream = null;
        FieldInsnNode list = null;
        MethodInsnNode made = null;
        for (MethodNode m : c.methods) {
            if ((m.access & (Opcodes.ACC_PRIVATE | Opcodes.ACC_STATIC)) != Opcodes.ACC_PRIVATE || !m.desc.equals("()L" + STREAM + ";") || !m.tryCatchBlocks.isEmpty()) continue;
            AbstractInsnNode[] i = code(m);
            if (i.length != 6 || !(ops(i, Opcodes.ALOAD, Opcodes.GETFIELD, Opcodes.INVOKEVIRTUAL, Opcodes.INVOKEDYNAMIC, Opcodes.INVOKEINTERFACE, Opcodes.ARETURN)
                || ops(i, Opcodes.ALOAD, Opcodes.GETFIELD, Opcodes.INVOKEINTERFACE, Opcodes.INVOKEDYNAMIC, Opcodes.INVOKEINTERFACE, Opcodes.ARETURN))) continue;
            if (!((FieldInsnNode) i[1]).owner.equals(owner) || !calls(i[2], null, "stream") || !calls(i[4], STREAM, "flatMap")) continue;
            if (stream != null) return new ZipSwap.Result(null, "two methods flatten a list of this class");
            stream = m;
            list = (FieldInsnNode) i[1];
            made = (MethodInsnNode) i[2];
        }
        if (stream == null) return new ZipSwap.Result(null, "no private method that only flattens a list");
        String type = made.owner;
        if (!type.equals("com/google/common/collect/ImmutableList") && !type.equals("java/util/List")) return new ZipSwap.Result(null, "the list is a " + type);
        MethodNode lambda = null;
        for (MethodNode m : c.methods) {
            if ((m.access & (Opcodes.ACC_SYNTHETIC | Opcodes.ACC_STATIC)) != Opcodes.ACC_SYNTHETIC || !m.desc.equals("()Ljava/util/Iterator;")) continue;
            AbstractInsnNode[] i = code(m);
            if (i.length != 4 || i[0].getOpcode() != Opcodes.ALOAD || !calls(i[1], owner, stream.name) || !calls(i[2], STREAM, "iterator") || i[3].getOpcode() != Opcodes.ARETURN) continue;
            if (lambda != null) return new ZipSwap.Result(null, "two lambdas iterate it");
            lambda = m;
        }
        if (lambda == null) return new ZipSwap.Result(null, "nothing iterates " + stream.name);
        LabelNode some = new LabelNode();
        InsnList head = new InsnList();
        head.add(new VarInsnNode(Opcodes.ALOAD, 0));
        head.add(new FieldInsnNode(Opcodes.GETFIELD, owner, list.name, list.desc));
        head.add(new MethodInsnNode(made.getOpcode(), type, "isEmpty", "()Z", made.itf));
        head.add(new JumpInsnNode(Opcodes.IFEQ, some));
        head.add(new MethodInsnNode(Opcodes.INVOKESTATIC, "java/util/Collections", "emptyIterator", "()Ljava/util/Iterator;", false));
        head.add(new InsnNode(Opcodes.ARETURN));
        head.add(some);
        head.add(new FrameNode(Opcodes.F_SAME, 0, null, 0, null));
        lambda.instructions.insert(head);
        ClassWriter w = new ClassWriter(0);
        c.accept(w);
        return new ZipSwap.Result(w.toByteArray(), "an entity without riders no longer builds a stream to say so (" + stream.name + ")");
    }
}
