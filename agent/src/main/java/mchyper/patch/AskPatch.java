// Families "worldgen-chunks.ready-chunk" and "worldgen-chunks.biome-list" (bridge/Asks): a thread that makes land no longer waits for the server thread to
// be handed a chunk that is there, and TerraBlender's biome list is not worked out again for every chunk.
package mchyper.patch;

import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

/**
 * {@code ServerChunkCache.getChunk} from another thread: the server thread would look the chunk up in the map of visible chunks, which the game reads from
 * other threads too, and hand out the finished step's chunk. Here the asking thread does that. A chunk that is not visible, not wanted that far, being
 * loaded or not finished goes the game's way. Not done: the ticket that would hold the chunk one more tick, and the server thread's own note of its last four.
 */
public final class AskPatch extends FamilyPatch implements Opcodes {
    private static final String S = "net/minecraft/server/level/", CACHE = S + "ServerChunkCache", HOLDER = S + "ChunkHolder", SOURCE = "net/minecraft/world/level/biome/BiomeSource",
        STATUS = "Lnet/minecraft/world/level/chunk/status/ChunkStatus;", CHUNK = "net/minecraft/world/level/chunk/ChunkAccess", ASKS = "mchyper/bridge/Asks", STREAM = "java/util/stream/Stream";
    static final String GET = "(II" + STATUS + "Z)L" + CHUNK + ";", PIN = "57599c2a1b699b61"; // NeoForge 21.1: only it notes a chunk being loaded

    @Override public String id() { return "worldgen-chunks.ready-chunk"; }

    @Override public boolean wants(String name, byte[] bytes) { return name.equals(CACHE) || name.equals(SOURCE); }

    @Override public boolean leansOn(String name) { return wants(name, null); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) { return name.equals(CACHE) ? ready(loader, in) : list(in); }

    private static ZipSwap.Result ready(ClassLoader loader, byte[] in) {
        String why = Hooks.verified(loader, in, CACHE, "getChunk", GET, PIN);
        if (!why.isEmpty()) return new ZipSwap.Result(null, why);
        ClassNode c = new ClassNode();
        new ClassReader(in).accept(c, ClassReader.EXPAND_FRAMES);
        MethodNode m = Hooks.method(c, "getChunk", GET);
        JumpInsnNode main = null;
        AbstractInsnNode end = null;
        for (AbstractInsnNode i : m.instructions) {
            if (main == null && i.getOpcode() == IF_ACMPEQ) main = (JumpInsnNode) i;
            if (main != null && end == null && i.getOpcode() == ARETURN) end = i;
        }
        if (main == null || end == null) return new ZipSwap.Result(null, "getChunk does not ask which thread it is on");
        int found = m.maxLocals++;
        LabelNode ask = new LabelNode();
        InsnList l = new InsnList();
        l.add(new VarInsnNode(ALOAD, 0));
        l.add(new VarInsnNode(ILOAD, 1));
        l.add(new VarInsnNode(ILOAD, 2));
        l.add(new VarInsnNode(ALOAD, 3));
        l.add(new MethodInsnNode(INVOKESPECIAL, CACHE, "mchyper$ready", "(II" + STATUS + ")L" + CHUNK + ";", false));
        l.add(new VarInsnNode(ASTORE, found));
        l.add(new VarInsnNode(ALOAD, found));
        l.add(new JumpInsnNode(IFNULL, ask));
        l.add(new MethodInsnNode(INVOKESTATIC, ASKS, "trust", "()Z", false));
        l.add(new JumpInsnNode(IFEQ, ask));
        l.add(new VarInsnNode(ALOAD, found));
        l.add(new InsnNode(ARETURN));
        l.add(ask);
        Object[] at = new Object[found - 5 + 6]; // the arguments, whatever a mod keeps in between (not needed again), and the chunk
        java.util.Arrays.fill(at, TOP);
        at[0] = CACHE; at[1] = INTEGER; at[2] = INTEGER; at[3] = STATUS.substring(1, STATUS.length() - 1); at[4] = INTEGER; at[at.length - 1] = CHUNK;
        l.add(new FrameNode(F_NEW, at.length, at, 0, new Object[0]));
        m.instructions.insert(main, l);
        InsnList t = new InsnList();
        t.add(new InsnNode(DUP));
        t.add(new VarInsnNode(ALOAD, found));
        t.add(new MethodInsnNode(INVOKESTATIC, ASKS, "compare", "(Ljava/lang/Object;Ljava/lang/Object;)V", false));
        m.instructions.insertBefore(end, t);

        MethodNode r = new MethodNode(ASM9, ACC_PRIVATE | ACC_SYNTHETIC, "mchyper$ready", "(II" + STATUS + ")L" + CHUNK + ";", null, null);
        Label no = new Label();
        r.visitVarInsn(ALOAD, 0);
        r.visitVarInsn(ILOAD, 1);
        r.visitVarInsn(ILOAD, 2);
        r.visitMethodInsn(INVOKESTATIC, "net/minecraft/world/level/ChunkPos", "asLong", "(II)J", false);
        r.visitMethodInsn(INVOKEVIRTUAL, CACHE, "getVisibleChunkIfPresent", "(J)L" + HOLDER + ";", false);
        r.visitVarInsn(ASTORE, 4);
        r.visitVarInsn(ALOAD, 4);
        r.visitJumpInsn(IFNULL, no);
        r.visitVarInsn(ALOAD, 4);
        r.visitFieldInsn(GETFIELD, HOLDER, "currentlyLoading", "Lnet/minecraft/world/level/chunk/LevelChunk;");
        r.visitJumpInsn(IFNONNULL, no);
        r.visitVarInsn(ALOAD, 4);
        r.visitMethodInsn(INVOKEVIRTUAL, HOLDER, "getTicketLevel", "()I", false);
        r.visitVarInsn(ALOAD, 3);
        r.visitMethodInsn(INVOKESTATIC, S + "ChunkLevel", "byStatus", "(" + STATUS + ")I", false);
        r.visitJumpInsn(IF_ICMPGT, no);
        r.visitVarInsn(ALOAD, 4);
        r.visitVarInsn(ALOAD, 3);
        r.visitMethodInsn(INVOKEVIRTUAL, HOLDER, "getChunkIfPresent", "(" + STATUS + ")L" + CHUNK + ";", false);
        r.visitInsn(ARETURN);
        r.visitLabel(no);
        r.visitFrame(F_NEW, 4, new Object[] {CACHE, INTEGER, INTEGER, STATUS.substring(1, STATUS.length() - 1)}, 0, new Object[0]);
        r.visitInsn(ACONST_NULL);
        r.visitInsn(ARETURN);
        c.methods.add(r);
        ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
        c.accept(w);
        return new ZipSwap.Result(w.toByteArray(), "a chunk that is there is handed to any thread at once");
    }

    /** {@code list.stream().distinct().collect(Collectors.toList())}, wherever a mod put it into the game's biome source. */
    private static ZipSwap.Result list(byte[] in) {
        ClassNode c = Hooks.node(in);
        int n = 0;
        for (MethodNode m : c.methods) for (AbstractInsnNode i : m.instructions.toArray()) {
            AbstractInsnNode[] x = new AbstractInsnNode[4];
            x[0] = i;
            for (int k = 1; k < 4 && x[k - 1] != null; k++) for (x[k] = x[k - 1].getNext(); x[k] instanceof LineNumberNode || x[k] instanceof LabelNode; ) x[k] = x[k].getNext();
            if (!calls(x[0], "java/util/List", "stream") || !calls(x[1], STREAM, "distinct") || !calls(x[2], "java/util/stream/Collectors", "toList") || !calls(x[3], STREAM, "collect")) continue;
            for (int k = 1; k < 4; k++) m.instructions.remove(x[k]);
            m.instructions.set(i, new MethodInsnNode(INVOKESTATIC, ASKS, "distinct", "(Ljava/util/List;)Ljava/util/List;", false));
            n++;
        }
        if (n == 0) return null;
        ClassWriter w = new ClassWriter(0);
        c.accept(w);
        return new ZipSwap.Result(w.toByteArray(), "a mod's list of the world's biomes is kept while it stays the same");
    }

    private static boolean calls(AbstractInsnNode i, String owner, String name) {
        return i instanceof MethodInsnNode && ((MethodInsnNode) i).owner.equals(owner) && ((MethodInsnNode) i).name.equals(name);
    }
}
