// Family "client-frame.cache-sweep": a cache that every frame asks each of its entries whether its time is up (Sodium's copies of chunk sections) asks
// only once the first of them can be. No Blood. Found by shape, not name.
package mchyper.patch;

import java.util.*;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

/**
 * The shape: {@code time = nanoTime(); map.values().removeIf(e -> time > e.stamp() + AGE)}. An entry's stamp is only ever set to {@code time}, which never goes
 * back, so after a sweep no entry can be up before the earliest {@code stamp + AGE} that sweep saw, nor before {@code time + AGE} if it came later. Until then
 * the sweep would remove nothing and is left out; the clock is still read and kept.
 */
public final class CacheSweepPatch extends FamilyPatch implements Opcodes {
    private static final String DUE = "mchyper$due";

    @Override public String id() { return "client-frame.cache-sweep"; }

    @Override public long needs() { return mchyper.bridge.Classes.RULES; }

    @Override public boolean wants(String name, byte[] bytes) { return NbtPatch.contains(bytes, "removeIf") && NbtPatch.contains(bytes, "nanoTime"); }

    private static boolean clock(ClassNode c, MethodInsnNode m) {
        if (m.owner.equals("java/lang/System")) return m.name.equals("nanoTime");
        MethodNode own = m.owner.equals(c.name) ? Hooks.method(c, m.name, m.desc) : null;
        if (own == null) return false;
        List<AbstractInsnNode> i = SkyPatch.code(own);
        return SkyPatch.ops(i, INVOKESTATIC, LRETURN) && ((MethodInsnNode) i.get(0)).owner.equals("java/lang/System") && ((MethodInsnNode) i.get(0)).name.equals("nanoTime");
    }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        ClassReader r = new ClassReader(in);
        ClassNode c = new ClassNode();
        r.accept(c, 0);
        for (MethodNode m : c.methods) {
            if (!m.desc.equals("()V")) continue;
            List<AbstractInsnNode> i = SkyPatch.code(m);
            if (!SkyPatch.ops(i, ALOAD, INVOKESTATIC, PUTFIELD, ALOAD, GETFIELD, INVOKEVIRTUAL, ALOAD, INVOKEDYNAMIC, INVOKEINTERFACE, POP, RETURN)
                || !clock(c, (MethodInsnNode) i.get(1)) || !((MethodInsnNode) i.get(5)).name.equals("values") || !((MethodInsnNode) i.get(8)).name.equals("removeIf")) continue;
            ZipSwap.Result other = new ZipSwap.Result(null, m.name + " removes by another rule");
            FieldInsnNode time = (FieldInsnNode) i.get(2);
            Object of = ((InvokeDynamicInsnNode) i.get(7)).bsmArgs[1];
            MethodNode up = of instanceof Handle && ((Handle) of).getOwner().equals(name) ? Hooks.method(c, ((Handle) of).getName(), ((Handle) of).getDesc()) : null;
            if (up == null || (up.access & ACC_STATIC) != 0) return other;
            List<AbstractInsnNode> u = SkyPatch.code(up);
            if (!SkyPatch.ops(u, ALOAD, GETFIELD, ALOAD, INVOKEVIRTUAL, GETSTATIC, LADD, LCMP, IFLE, ICONST_1, GOTO, ICONST_0, IRETURN)) return other;
            FieldInsnNode reads = (FieldInsnNode) u.get(1), age = (FieldInsnNode) u.get(4);
            MethodInsnNode stamp = (MethodInsnNode) u.get(3);
            if (!reads.name.equals(time.name) || !time.owner.equals(name) || !time.desc.equals("J") || !stamp.desc.equals("()J")) return other;
            for (MethodNode k : c.methods) for (AbstractInsnNode w : k.instructions.toArray()) {
                if (w.getOpcode() == PUTFIELD && k != m && !k.name.equals("<init>") && ((FieldInsnNode) w).name.equals(time.name) && ((FieldInsnNode) w).owner.equals(name))
                    return new ZipSwap.Result(null, k.name + " also sets the time");
                if (w.getOpcode() != INVOKEVIRTUAL || !((MethodInsnNode) w).owner.equals(stamp.owner) || !((MethodInsnNode) w).desc.equals("(J)V")) continue;
                AbstractInsnNode with = w.getPrevious();
                if (with.getOpcode() != GETFIELD || !((FieldInsnNode) with).name.equals(time.name)) return new ZipSwap.Result(null, k.name + " stamps with another time");
            }
            c.fields.add(new FieldNode(ACC_PRIVATE | ACC_SYNTHETIC | ACC_TRANSIENT, DUE, "J", null, null));
            LabelNode go = new LabelNode();
            InsnList l = new InsnList();
            l.add(new VarInsnNode(ALOAD, 0));
            l.add(new FieldInsnNode(GETFIELD, name, time.name, "J"));
            l.add(new VarInsnNode(ALOAD, 0));
            l.add(new FieldInsnNode(GETFIELD, name, DUE, "J"));
            l.add(new InsnNode(LCMP));
            l.add(new JumpInsnNode(IFGT, go));
            l.add(new InsnNode(RETURN));
            l.add(go);
            l.add(new FrameNode(F_SAME, 0, null, 0, null));
            l.add(new VarInsnNode(ALOAD, 0));
            l.add(new VarInsnNode(ALOAD, 0));
            l.add(new FieldInsnNode(GETFIELD, name, time.name, "J"));
            l.add(new FieldInsnNode(GETSTATIC, age.owner, age.name, "J"));
            l.add(new InsnNode(LADD));
            l.add(new FieldInsnNode(PUTFIELD, name, DUE, "J"));
            m.instructions.insert(i.get(2), l);
            InsnList e = new InsnList();
            e.add(new VarInsnNode(ALOAD, 0));
            e.add(new VarInsnNode(ALOAD, 0));
            e.add(new FieldInsnNode(GETFIELD, name, DUE, "J"));
            e.add(new VarInsnNode(ALOAD, 1));
            e.add(new MethodInsnNode(INVOKEVIRTUAL, stamp.owner, stamp.name, stamp.desc, false));
            e.add(new FieldInsnNode(GETSTATIC, age.owner, age.name, "J"));
            e.add(new InsnNode(LADD));
            e.add(new MethodInsnNode(INVOKESTATIC, "java/lang/Math", "min", "(JJ)J", false));
            e.add(new FieldInsnNode(PUTFIELD, name, DUE, "J"));
            up.instructions.insert(e);
            ClassWriter w = new ClassWriter(r, ClassWriter.COMPUTE_MAXS);
            c.accept(w);
            return new ZipSwap.Result(w.toByteArray(), m.name + " looks through its entries only when the first can be up");
        }
        return null;
    }
}
