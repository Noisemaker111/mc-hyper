// Family "client-frame.sky-colour": the blend of biome colours behind the sky and the fog keeps the biomes it looked up (bridge/Skies). No Blood.
// Found by shape in any version, loader or mod: no name of the game's or of Sodium's is asked for.
package mchyper.patch;

import java.util.*;
import mchyper.bridge.*;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class SkyPatch extends FamilyPatch implements Opcodes {
    private static final String BRIDGE = "mchyper/bridge/Skies", OBJ = "Ljava/lang/Object;";

    @Override public String id() { return Skies.PART.id(); }

    @Override public long needs() { return Classes.PLACES; }

    @Override public boolean wants(String name, byte[] bytes) { return NbtPatch.contains(bytes, "III)"); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        ClassReader r = new ClassReader(in);
        ClassNode c = new ClassNode();
        r.accept(c, 0);
        String how = "";
        boolean changed = false;
        for (MethodNode m : new ArrayList<MethodNode>(c.methods)) {
            if (blends(m)) {
                blend(c, m);
                Skies.PART.proved("a blend");
                how += m.name + " asks for each biome once; ";
                changed = true;
            }
            for (AbstractInsnNode i : m.instructions.toArray()) {
                MethodNode q = question(c, m, i);
                if (q == null) continue;
                MethodInsnNode found = biome(q);
                if (found == null) { how += q.name + " is not a question about a biome alone; "; continue; }
                InsnList l = new InsnList();
                l.add(new InsnNode(DUP));
                l.add(new MethodInsnNode(INVOKESTATIC, BRIDGE, "saw", "(" + OBJ + ")V", false));
                q.instructions.insert(found, l);
                how += q.name + " tells its biome; ";
                changed = true;
            }
            FieldInsnNode f = holds(c, m);
            if (f == null) continue;
            InsnList l = new InsnList();
            l.add(new VarInsnNode(ALOAD, 0));
            l.add(new VarInsnNode(ALOAD, 0));
            l.add(new FieldInsnNode(GETFIELD, f.owner, f.name, f.desc));
            l.add(new MethodInsnNode(INVOKESTATIC, BRIDGE, "section", "(" + OBJ + OBJ + ")V", false));
            m.instructions.insert(l);
            Skies.PART.proved("a section");
            how += m.name + " says which section answered; ";
            changed = true;
        }
        if (how.isEmpty()) return null;
        if (!changed) return new ZipSwap.Result(null, how);
        ClassWriter w = new ClassWriter(r, ClassWriter.COMPUTE_MAXS);
        c.accept(w);
        return new ZipSwap.Result(w.toByteArray(), how + "shadow-verified at run time");
    }

    static List<AbstractInsnNode> code(MethodNode m) {
        List<AbstractInsnNode> l = new ArrayList<AbstractInsnNode>();
        for (AbstractInsnNode i : m.instructions.toArray()) if (i.getOpcode() >= 0) l.add(i);
        return l;
    }

    /** Whether these are exactly these instructions, in order. */
    static boolean ops(List<AbstractInsnNode> c, int... want) {
        if (c.size() != want.length) return false;
        for (int i = 0; i < want.length; i++) if (c.get(i).getOpcode() != want[i]) return false;
        return true;
    }

    /** A static (place, question, ..) to the place's own type that asks one question of three ints in loops of six and weighs the answers with a table of doubles. */
    private static boolean blends(MethodNode m) {
        Type[] a = Type.getArgumentTypes(m.desc);
        if ((m.access & ACC_STATIC) == 0 || a.length < 2 || a[0].getSort() != Type.OBJECT || !a[0].equals(Type.getReturnType(m.desc)) || a[1].getSort() != Type.OBJECT) return false;
        int asks = 0, sixes = 0, weights = 0;
        for (AbstractInsnNode i : m.instructions.toArray()) {
            if (i.getOpcode() == INVOKEINTERFACE && ((MethodInsnNode) i).owner.equals(a[1].getInternalName())) {
                if (!((MethodInsnNode) i).desc.startsWith("(III)")) return false;
                asks++;
            }
            if (i.getOpcode() == BIPUSH && ((IntInsnNode) i).operand == 6) sixes++;
            if (i.getOpcode() == DALOAD) weights++;
        }
        return asks == 1 && sixes >= 3 && weights >= 3;
    }

    private static void blend(ClassNode c, MethodNode m) {
        String asker = Type.getArgumentTypes(m.desc)[1].getInternalName();
        for (AbstractInsnNode i : m.instructions.toArray()) {
            if (i.getOpcode() != INVOKEINTERFACE || !((MethodInsnNode) i).owner.equals(asker)) continue;
            MethodInsnNode ask = (MethodInsnNode) i;
            Type of = Type.getReturnType(ask.desc);
            boolean number = of.getSort() == Type.INT;
            String desc = "(L" + ask.owner + ";III)" + of.getDescriptor();
            MethodNode n = new MethodNode(ACC_PRIVATE | ACC_STATIC | ACC_SYNTHETIC, "mchyper$ask", desc, null, null);
            LabelNode again = new LabelNode(), none = new LabelNode(), game = new LabelNode();
            InsnList l = n.instructions;
            for (int k = 1; k <= 3; k++) l.add(new VarInsnNode(ILOAD, k));
            l.add(new MethodInsnNode(INVOKESTATIC, BRIDGE, "turn", "(III)I", false));
            l.add(new VarInsnNode(ISTORE, 4));
            l.add(again);
            l.add(new FrameNode(F_APPEND, 1, new Object[] { INTEGER }, 0, null));
            l.add(new VarInsnNode(ILOAD, 4));
            l.add(new JumpInsnNode(IFLT, none));
            l.add(new VarInsnNode(ILOAD, 4));
            l.add(new MethodInsnNode(INVOKESTATIC, BRIDGE, number ? "number" : "value", number ? "(I)I" : "(I)" + OBJ, false));
            if (!number) l.add(new TypeInsnNode(CHECKCAST, of.getInternalName()));
            l.add(new InsnNode(of.getOpcode(IRETURN)));
            l.add(none);
            l.add(new FrameNode(F_SAME, 0, null, 0, null));
            l.add(new VarInsnNode(ILOAD, 4));
            l.add(new InsnNode(ICONST_M1)); // Skies.ASK
            l.add(new JumpInsnNode(IF_ICMPEQ, game));
            l.add(new VarInsnNode(ALOAD, 0));
            for (String at : new String[] { "x", "y", "z" }) l.add(new MethodInsnNode(INVOKESTATIC, BRIDGE, at, "()I", false));
            l.add(new MethodInsnNode(INVOKEINTERFACE, ask.owner, ask.name, ask.desc, true));
            l.add(new MethodInsnNode(INVOKESTATIC, BRIDGE, "probed", number ? "(I)I" : "(" + OBJ + ")I", false));
            l.add(new VarInsnNode(ISTORE, 4));
            l.add(new JumpInsnNode(GOTO, again));
            l.add(game);
            l.add(new FrameNode(F_SAME, 0, null, 0, null));
            l.add(new VarInsnNode(ALOAD, 0));
            for (int k = 1; k <= 3; k++) l.add(new VarInsnNode(ILOAD, k));
            l.add(new MethodInsnNode(INVOKEINTERFACE, ask.owner, ask.name, ask.desc, true));
            l.add(new InsnNode(DUP));
            l.add(new MethodInsnNode(INVOKESTATIC, BRIDGE, "told", number ? "(I)V" : "(" + OBJ + ")V", false));
            l.add(new InsnNode(of.getOpcode(IRETURN)));
            c.methods.add(n);
            m.instructions.set(i, new MethodInsnNode(INVOKESTATIC, c.name, n.name, desc, false));
        }
        InsnList l = new InsnList();
        l.add(new VarInsnNode(ALOAD, 1)); // the place before it is one slot, an object
        l.add(new MethodInsnNode(INVOKESTATIC, BRIDGE, "begin", "(" + OBJ + ")V", false));
        m.instructions.insert(l);
    }

    /** The code of a question made here and handed, in this method, to something shaped like a blend; else null. */
    private static MethodNode question(ClassNode c, MethodNode in, AbstractInsnNode i) {
        if (!(i instanceof InvokeDynamicInsnNode)) return null;
        InvokeDynamicInsnNode d = (InvokeDynamicInsnNode) i;
        if (!d.bsm.getOwner().equals("java/lang/invoke/LambdaMetafactory") || !(d.bsmArgs[1] instanceof Handle) || !d.bsmArgs[0].toString().startsWith("(III)")) return null;
        String type = Type.getReturnType(d.desc).getDescriptor();
        boolean blended = false;
        for (AbstractInsnNode k : in.instructions.toArray()) if (k.getOpcode() == INVOKESTATIC) {
            Type[] a = Type.getArgumentTypes(((MethodInsnNode) k).desc);
            blended |= a.length >= 2 && a[1].getDescriptor().equals(type) && a[0].equals(Type.getReturnType(((MethodInsnNode) k).desc));
        }
        Handle h = (Handle) d.bsmArgs[1];
        return blended && h.getOwner().equals(c.name) ? Hooks.method(c, h.getName(), h.getDesc()) : null;
    }

    /** The one look-up all three numbers go into and nothing else sees, in code without a branch; else null. */
    private static MethodInsnNode biome(MethodNode q) {
        if (!q.desc.contains("III)")) return null;
        int z = (q.access & ACC_STATIC) == 0 ? 1 : 0;
        for (Type t : Type.getArgumentTypes(q.desc)) z += t.getSize();
        int x = z - 3, loads = 0;
        MethodInsnNode found = null;
        List<AbstractInsnNode> code = code(q);
        for (int k = 0; k < code.size(); k++) {
            AbstractInsnNode i = code.get(k);
            if (i instanceof JumpInsnNode || i instanceof IincInsnNode || i instanceof VarInsnNode && i.getOpcode() >= ISTORE) return null;
            if (i.getOpcode() != ILOAD || ((VarInsnNode) i).var < x) continue;
            if (((VarInsnNode) i).var != x + loads++) return null;
            AbstractInsnNode then = code.get(k + 1);
            if (loads < 3) {
                if (then.getOpcode() != ILOAD) return null;
                continue;
            }
            if (!(then instanceof MethodInsnNode) || !((MethodInsnNode) then).desc.startsWith("(III)L")) return null;
            found = (MethodInsnNode) then;
        }
        return loads == 3 ? found : null;
    }

    /**
     * The field a section keeps its biomes in, when this method does nothing but look one up in it. Blocks are looked up the same way; they are told apart by
     * what holds them: biomes sit behind an interface nobody can write through, so a section that got others holds another object.
     */
    private static FieldInsnNode holds(ClassNode c, MethodNode m) {
        if (!m.desc.startsWith("(III)L") || (m.access & ACC_STATIC) != 0) return null;
        List<AbstractInsnNode> i = code(m);
        if (!ops(i, ALOAD, GETFIELD, ILOAD, ILOAD, ILOAD, INVOKEINTERFACE, CHECKCAST, ARETURN)) return null;
        FieldInsnNode f = (FieldInsnNode) i.get(1);
        MethodInsnNode get = (MethodInsnNode) i.get(5);
        return f.owner.equals(c.name) && f.desc.equals("L" + get.owner + ";") && get.desc.equals("(III)" + OBJ) ? f : null;
    }
}
