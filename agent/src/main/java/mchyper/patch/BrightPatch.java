// Family "block-tick.light-compare": code that asks how light a place is only to compare it with a number (grass and dirt that spread, crops, mushrooms, whichever mod's) is answered from one
// light where one settles it (src/game/.../HyperBright). No Blood: it is one or two looks in memory Java holds. Found by the comparison alone, in any class.
package mchyper.patch;

import java.util.*;
import mchyper.bridge.*;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class BrightPatch extends FamilyPatch implements Opcodes {
    private static final String L = "net/minecraft/world/level/", ENGINE = L + "lighting/LevelLightEngine", POS = "Lnet/minecraft/core/BlockPos;", NOW = "(" + POS + ")I", LESS = "(" + POS + "I)I", LOCAL = "getMaxLocalRawBrightness", RAW = "getRawBrightness";
    /** Class to "name descriptor hash" of the methods that must be the game's own; a second hash is NeoForge's build. */
    private static final Map<String, String[]> SHAPES = new HashMap<String, String[]>();
    static {
        SHAPES.put(L + "LevelReader", new String[] { LOCAL + " " + NOW + " 3d135eed1d220747", LOCAL + " " + LESS + " f959fe00ac1950f5,0c8c4b7e5bdca42b" });
        SHAPES.put(L + "BlockAndTintGetter", new String[] { RAW + " " + LESS + " d8ec30d695f4d5a4" });
        SHAPES.put(ENGINE, new String[] { RAW + " " + LESS + " 344be119e0ecc420" });
        Brights.PART.needed = SHAPES.size();
    }

    @Override public String id() { return Brights.PART.id(); }

    @Override public long needs() { return Classes.BRIGHT; }

    @Override public boolean leansOn(String name) { return SHAPES.containsKey(name); }

    @Override public boolean wants(String name, byte[] bytes) { return true; }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        ClassNode c = Hooks.node(in);
        boolean leans = SHAPES.containsKey(name);
        if (leans) try {
            for (String one : SHAPES.get(name)) {
                String[] p = one.split(" ");
                String why = Hooks.pinned(loader, in, name, p[0], p[1], Arrays.asList(p[2].split(",")));
                if (!why.isEmpty()) throw new Exception(why);
            }
            if (name.equals(ENGINE)) {
                int n = 0;
                for (FieldNode f : c.fields) if (f.name.equals("skyEngine") || f.name.equals("blockEngine")) { f.access = f.access & ~(ACC_PRIVATE | ACC_PROTECTED) | ACC_PUBLIC; n++; }
                if (n != 2) throw new Exception("it has " + n + " kinds of light");
                AroundPatch.define(c, "HyperBright", L + "lighting/HyperBright");
            }
            Brights.PART.proved(name);
        } catch (Exception e) {
            String why = name.substring(name.lastIndexOf('/') + 1) + ": " + e.getMessage();
            Brights.PART.refuse(why);
            return new ZipSwap.Result(null, why);
        }
        int n = (c.version & 0xffff) < V1_8 ? 0 : compares(c);
        if (n == 0 && !name.equals(ENGINE)) return leans ? new ZipSwap.Result(in, "shape proved unchanged") : null;
        ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
        c.accept(w);
        return new ZipSwap.Result(w.toByteArray(), n > 0 ? n + " comparison(s) of a place's light need one light where one settles it" : "its two lights can be read apart");
    }

    /** Sends each question about light whose answer meets a number at once to a method beside it, which asks {@link Brights} first and else asks as before. */
    static int compares(ClassNode c) {
        List<MethodNode> made = new ArrayList<MethodNode>();
        for (MethodNode m : c.methods) for (AbstractInsnNode i : m.instructions.toArray()) {
            if (i.getOpcode() != INVOKEVIRTUAL && i.getOpcode() != INVOKEINTERFACE) continue;
            MethodInsnNode ask = (MethodInsnNode) i;
            boolean now = ask.name.equals(LOCAL) && ask.desc.equals(NOW);
            if (!now && !((ask.name.equals(LOCAL) || ask.name.equals(RAW)) && ask.desc.equals(LESS))) continue;
            AbstractInsnNode with = Sym.real(i.getNext()), then = with == null ? null : Sym.real(with.getNext());
            if (then == null) continue;
            int want = number(with);
            if (then.getOpcode() == IF_ICMPGT || then.getOpcode() == IF_ICMPLE) want++;
            else if (then.getOpcode() != IF_ICMPLT && then.getOpcode() != IF_ICMPGE) continue;
            if (want < 1 || want > 15) continue;
            String desc = "(L" + ask.owner + ";" + ask.desc.substring(1), name = "mchyper$bright" + made.size();
            MethodNode q = new MethodNode(ACC_PRIVATE | ACC_STATIC | ACC_SYNTHETIC, name, desc, null, null);
            LabelNode go = new LabelNode();
            int v = now ? 2 : 3;
            q.visitVarInsn(ALOAD, 0);
            q.visitVarInsn(ALOAD, 1);
            if (now) q.visitLdcInsn(Integer.MIN_VALUE); else q.visitVarInsn(ILOAD, 2);
            q.visitIntInsn(BIPUSH, want);
            q.visitMethodInsn(INVOKESTATIC, "mchyper/bridge/Brights", "atLeast", "(Ljava/lang/Object;Ljava/lang/Object;II)I", false);
            q.visitVarInsn(ISTORE, v);
            q.visitVarInsn(ILOAD, v);
            q.instructions.add(new JumpInsnNode(IFLT, go));
            q.visitVarInsn(ILOAD, v);
            q.visitInsn(IRETURN);
            q.instructions.add(go);
            q.instructions.add(new FrameNode(F_APPEND, 1, new Object[] { INTEGER }, 0, null));
            q.visitVarInsn(ALOAD, 0);
            q.visitVarInsn(ALOAD, 1);
            if (!now) q.visitVarInsn(ILOAD, 2);
            q.visitMethodInsn(ask.getOpcode(), ask.owner, ask.name, ask.desc, ask.itf);
            q.visitInsn(IRETURN);
            made.add(q);
            m.instructions.set(i, new MethodInsnNode(INVOKESTATIC, c.name, name, desc, (c.access & ACC_INTERFACE) != 0));
        }
        c.methods.addAll(made);
        return made.size();
    }

    /** The number an instruction pushes, 99 when it pushes none. */
    private static int number(AbstractInsnNode i) {
        int op = i.getOpcode();
        return op >= ICONST_0 && op <= ICONST_5 ? op - ICONST_0 : op == BIPUSH ? ((IntInsnNode) i).operand : 99;
    }
}
