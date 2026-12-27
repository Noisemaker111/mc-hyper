// Family "chunk-tick.idle-chunks": after a level's chunk tick (patch/TickPatch) only chunks where a block or the light changed are asked for news to send. No Blood: it is a flag for each chunk.
package mchyper.patch;

import java.util.*;
import mchyper.bridge.Ticks;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class IdlePatch extends FamilyPatch implements Opcodes {
    private static final String N = "net/minecraft/", HOLDER = N + "server/level/ChunkHolder";
    private static final String[] SHAPES = { "broadcastChanges (L" + N + "world/level/chunk/LevelChunk;)V c8273908524c0a3c", "blockChanged (L" + N + "core/BlockPos;)V 1418b76665ae1163", "sectionLightChanged (L" + N + "world/level/LightLayer;I)V 9c40b838c713d474" };
    private static final List<String> NEWS = Arrays.asList("hasChangedSections", "skyChangedLightSectionFilter", "blockChangedLightSectionFilter");

    static { Ticks.IDLE.needed = 1; }

    @Override public String id() { return Ticks.IDLE.id(); }

    @Override public boolean wants(String name, byte[] bytes) { return name.equals(HOLDER); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        try {
            ClassNode c = Hooks.node(in);
            Set<String> own = new HashSet<String>(Collections.singleton("<init>"));
            for (String one : SHAPES) {
                String[] p = one.split(" ");
                String why = Hooks.pinned(loader, in, name, p[0], p[1], p[2]);
                if (!why.isEmpty()) throw new Exception(why);
                own.add(p[0]);
            }
            for (MethodNode m : c.methods) if (!own.contains(m.name)) for (AbstractInsnNode i : m.instructions)
                if (i instanceof FieldInsnNode && NEWS.contains(((FieldInsnNode) i).name)) throw new Exception(m.name + " has a hand in what changed");
            int n = 0;
            for (FieldNode f : c.fields) if (NEWS.contains(f.name)) { f.access = f.access & ~(ACC_PRIVATE | ACC_PROTECTED) | ACC_PUBLIC; n++; }
            if (n != 3) throw new Exception("it keeps what changed another way");
            c.fields.add(new FieldNode(ACC_PUBLIC | ACC_SYNTHETIC | ACC_TRANSIENT, "mchyper$row", "I", null, null));
            for (int k = 1; k < 3; k++) {
                InsnList l = new InsnList();
                l.add(new VarInsnNode(ALOAD, 0));
                l.add(new FieldInsnNode(GETFIELD, HOLDER, "mchyper$row", "I"));
                l.add(new MethodInsnNode(INVOKESTATIC, "mchyper/bridge/Ticks", "news", "(I)V", false));
                Hooks.method(c, SHAPES[k].split(" ")[0], SHAPES[k].split(" ")[1]).instructions.insert(l);
            }
            ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
            c.accept(w);
            Ticks.IDLE.proved(name);
            return new ZipSwap.Result(w.toByteArray(), "a chunk with nothing to tell its players is passed over; shadow-verified at run time");
        } catch (Exception e) {
            String why = "ChunkHolder: " + e.getMessage();
            Ticks.IDLE.refuse(why);
            return new ZipSwap.Result(null, why);
        }
    }
}
