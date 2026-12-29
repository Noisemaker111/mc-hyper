// Family "net-protocol.long-arrays": the loop of FriendlyByteBuf.writeLongArray is one copy (src/game/.../HyperLongs). How many there are stays
// the game's to write; so does the loop, for a buffer that is in pieces or writes single numbers its own way.
package mchyper.patch;

import mchyper.bridge.Longs;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class LongsPatch extends FamilyPatch implements Opcodes {
    private static final String NET = "net/minecraft/network/", BUF = NET + "FriendlyByteBuf", SOURCE = "Lio/netty/buffer/ByteBuf;";
    private static final String[][] SHAPES = { { "writeLongArray", "([J)L" + BUF + ";", "5a9673dd5ec0b4a5" }, { "writeLong", "(J)L" + BUF + ";", "1fedf44aa4e09b1b" } };
    static { Longs.PART.needed = 1; }

    @Override public String id() { return Longs.PART.id(); }

    @Override public boolean wants(String name, byte[] bytes) { return name.equals(BUF); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        try {
            ClassNode c = Hooks.node(in);
            for (String[] p : SHAPES) {
                String why = Hooks.pinned(loader, in, name, p[0], p[1], p[2]);
                if (!why.isEmpty()) {
                    MethodNode m = Hooks.method(c, p[0], p[1]);
                    if (m == null || !Structural.hasNoMixin(c, m)) throw new Exception(why);
                }
            }
            instead(Hooks.method(c, SHAPES[0][0], SHAPES[0][1]));
            AroundPatch.define(c, "HyperLongs", null);
            Longs.PART.proved(name);
            ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
            c.accept(w);
            return new ZipSwap.Result(w.toByteArray(), "a list of long numbers is copied whole; shadow-verified at run time");
        } catch (Exception e) {
            String why = name.substring(name.lastIndexOf('/') + 1) + ": " + e.getMessage();
            Longs.PART.refuse(why);
            return new ZipSwap.Result(null, why);
        }
    }

    /** Asks HyperLongs before the loop is set up, and is done if that did the work. */
    private static void instead(MethodNode m) throws Exception {
        JumpInsnNode loop = null;
        for (AbstractInsnNode i : m.instructions) if (i.getOpcode() == IF_ICMPGE) { if (loop != null) throw new Exception(m.name + " has two loops"); loop = (JumpInsnNode) i; }
        AbstractInsnNode first = loop;
        while (first != null && first.getOpcode() != POP) first = first.getPrevious(); // how many there are is written
        if (first == null) throw new Exception(m.name + " has no loop");
        first = first.getNext();
        InsnList l = new InsnList();
        l.add(new VarInsnNode(ALOAD, 0));
        l.add(new VarInsnNode(ALOAD, 0));
        l.add(new FieldInsnNode(GETFIELD, BUF, "source", SOURCE));
        l.add(new VarInsnNode(ALOAD, 1));
        l.add(new MethodInsnNode(INVOKESTATIC, NET + "HyperLongs", "write", "(L" + BUF + ";" + SOURCE + "[J)Z", false));
        LabelNode go = new LabelNode();
        l.add(new JumpInsnNode(IFEQ, go));
        l.add(new VarInsnNode(ALOAD, 0));
        l.add(new InsnNode(ARETURN));
        l.add(go);
        l.add(new FrameNode(F_SAME, 0, null, 0, null));
        m.instructions.insertBefore(first, l);
    }
}
