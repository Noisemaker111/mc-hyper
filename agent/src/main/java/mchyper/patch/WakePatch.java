// Family "net-protocol.wake": the server thread hands each packet to the network thread and wakes it, a system call every time that thread has gone to sleep.
// A packet sent without a flush reaches nobody before the flush that follows, so it only joins the queue; the flush wakes the thread as in the game.
package mchyper.patch;

import java.util.*;
import mchyper.map.ShapeHash;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

/**
 * No Blood: a call that is not made. Order is kept, since both kinds go into the network thread's one queue. Every 128th packet of a
 * connection still wakes it, so that encoding goes on beside the tick instead of piling up behind it.
 */
public final class WakePatch extends FamilyPatch implements Opcodes {
    private static final String CONNECTION = "net/minecraft/network/Connection", LOOP = "io/netty/channel/EventLoop", QUEUE = "io/netty/util/concurrent/SingleThreadEventExecutor",
        SEND = "(Lnet/minecraft/network/protocol/Packet;Lnet/minecraft/network/PacketSendListener;Z)V", RUN = "mchyper$run", RUN_DESC = "(L" + LOOP + ";Ljava/lang/Runnable;ZI)V";

    @Override public String id() { return "net-protocol.wake"; }

    @Override public boolean wants(String name, byte[] bytes) { return name.equals(CONNECTION); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        String is = ShapeHash.ofMethod(in, "sendPacket", SEND);
        if (!"1d8728d8044d67ec".equals(is)) return new ZipSwap.Result(null, "sendPacket is not the code this was read from (" + is + ")");
        ClassNode queue = TrackSweep.classes(loader).get(QUEUE);
        MethodNode lazy = queue == null ? null : Hooks.method(queue, "lazyExecute", "(Ljava/lang/Runnable;)V");
        if (lazy == null || (lazy.access & ACC_PUBLIC) == 0) return new ZipSwap.Result(null, "this Netty cannot queue a task without waking its thread");
        ClassNode c = Hooks.node(in);
        for (AbstractInsnNode i : Hooks.method(c, "sendPacket", SEND).instructions.toArray()) {
            if (!(i instanceof MethodInsnNode) || !((MethodInsnNode) i).name.equals("execute")) continue;
            InsnList l = new InsnList();
            l.add(new VarInsnNode(ILOAD, 3));
            l.add(new VarInsnNode(ALOAD, 0));
            l.add(new FieldInsnNode(GETFIELD, CONNECTION, "sentPackets", "I"));
            l.add(new MethodInsnNode(INVOKESTATIC, CONNECTION, RUN, RUN_DESC, false));
            Hooks.method(c, "sendPacket", SEND).instructions.insert(i, l);
            Hooks.method(c, "sendPacket", SEND).instructions.remove(i);
        }
        MethodNode m = new MethodNode(ACC_PRIVATE | ACC_STATIC | ACC_SYNTHETIC, RUN, RUN_DESC, null, null);
        Label wake = new Label();
        m.visitVarInsn(ILOAD, 2);
        m.visitJumpInsn(IFNE, wake);
        m.visitVarInsn(ILOAD, 3);
        m.visitIntInsn(BIPUSH, 127);
        m.visitInsn(IAND);
        m.visitJumpInsn(IFEQ, wake);
        m.visitVarInsn(ALOAD, 0);
        m.visitTypeInsn(INSTANCEOF, QUEUE);
        m.visitJumpInsn(IFEQ, wake);
        m.visitVarInsn(ALOAD, 0);
        m.visitTypeInsn(CHECKCAST, QUEUE);
        m.visitVarInsn(ALOAD, 1);
        m.visitMethodInsn(INVOKEVIRTUAL, QUEUE, "lazyExecute", "(Ljava/lang/Runnable;)V", false);
        m.visitInsn(RETURN);
        m.visitLabel(wake);
        m.visitFrame(F_SAME, 0, null, 0, null);
        m.visitVarInsn(ALOAD, 0);
        m.visitVarInsn(ALOAD, 1);
        m.visitMethodInsn(INVOKEINTERFACE, LOOP, "execute", "(Ljava/lang/Runnable;)V", true);
        m.visitInsn(RETURN);
        c.methods.add(m);
        ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
        c.accept(w);
        return new ZipSwap.Result(w.toByteArray(), "a packet that waits for a later flush no longer wakes the network thread");
    }
}
