// Family "empty-streams": the game and its mods ask lists that are nearly always empty through a Java stream (which of a creature's items is a relic, which
// rider does this). Where the pipeline is built and finished on the spot, an empty list answers at once. No Blood.
package mchyper.patch;

import java.util.*;
import mchyper.bridge.Quiet;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

/**
 * Only a straight run of instructions counts: {@code list.stream()}, then steps from {@link Quiet#STEPS} and one end from {@link Quiet#ENDS}, with nothing
 * between them but values being loaded and lambdas made. So nothing can fill the list on the way, and no one else gets hold of the stream.
 */
public final class StreamPatch extends FamilyPatch implements Opcodes {
    private static final String STREAM = "java/util/stream/Stream";

    @Override public String id() { return Quiet.ID; }

    @Override public long needs() { return mchyper.bridge.Classes.STREAMS; }

    @Override public boolean wants(String name, byte[] bytes) { return NbtPatch.contains(bytes, STREAM); }

    /** Whether this makes a stream of a list that is one of the JDK's collection types as far as the code says. */
    private static boolean makes(AbstractInsnNode i) {
        if (!(i instanceof MethodInsnNode)) return false;
        MethodInsnNode m = (MethodInsnNode) i;
        return m.name.equals("stream") && m.desc.equals("()L" + STREAM + ";") && (m.owner.equals("java/util/List") || m.owner.equals("java/util/Collection") || m.owner.equals("java/util/ArrayList"));
    }

    /** Whether the stream made here is finished in the same breath. */
    static boolean closed(AbstractInsnNode from) {
        for (AbstractInsnNode i = from.getNext(); i != null; i = i.getNext()) {
            int op = i.getOpcode();
            if (i instanceof LineNumberNode || i instanceof LabelNode) continue; // where a jump could land there is a frame too, and that ends the run
            if (op < 0) return false;
            if (op >= ACONST_NULL && op <= ALOAD) continue;
            if (op == GETFIELD) continue;
            if (i instanceof InvokeDynamicInsnNode && ((InvokeDynamicInsnNode) i).bsm.getOwner().equals("java/lang/invoke/LambdaMetafactory")) continue;
            if (!(i instanceof MethodInsnNode)) return false;
            MethodInsnNode m = (MethodInsnNode) i;
            if (m.owner.equals("java/util/stream/Collectors")) continue; // makes a collector and looks at nothing
            if (!m.owner.equals(STREAM) || m.getOpcode() != INVOKEINTERFACE) return false;
            if (Quiet.ENDS.contains(m.name)) return !m.name.equals("collect") || m.desc.equals("(Ljava/util/stream/Collector;)Ljava/lang/Object;");
            if (!Quiet.STEPS.contains(m.name)) return false;
        }
        return false;
    }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        ClassReader r = new ClassReader(in);
        ClassNode c = new ClassNode();
        r.accept(c, 0);
        int n = 0;
        for (MethodNode m : c.methods) for (AbstractInsnNode i : m.instructions.toArray()) if (makes(i) && closed(i)) {
            m.instructions.set(i, new MethodInsnNode(INVOKESTATIC, "mchyper/bridge/Quiet", "stream", "(Ljava/util/Collection;)L" + STREAM + ";", false));
            n++;
        }
        if (n == 0) return null;
        ClassWriter w = new ClassWriter(r, 0);
        c.accept(w);
        return new ZipSwap.Result(w.toByteArray(), n + " question(s) an empty list answers at once");
    }
}
