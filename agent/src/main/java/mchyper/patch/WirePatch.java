// Family "net-protocol.batch": the bundle unpacker hands packets to a batch (src/game/.../HyperWire) that replaces the handlers after it
// while they are the game's own. Every handler it stands in for must have the exact shape it was ported from.
package mchyper.patch;

import java.util.*;
import mchyper.bridge.Wire;
import mchyper.map.ShapeHash;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class WirePatch extends FamilyPatch {
    private static final String NET = "net/minecraft/network/", UNPACKER = NET + "PacketBundleUnpacker", BATCH = NET + "HyperWire", CTX = "Lio/netty/channel/ChannelHandlerContext;",
        PROMISE = "Lio/netty/channel/ChannelPromise;", ON = "mchyper$on";
    /** Class to "name descriptor hash...". */
    private static final Map<String, String> SHAPES = new HashMap<String, String>();

    static {
        SHAPES.put(UNPACKER, "encode (" + CTX + "Lnet/minecraft/network/protocol/Packet;Ljava/util/List;)V 867b6006be689ef9 7406f3952a62b6d1");
        SHAPES.put(NET + "PacketEncoder", "encode (" + CTX + "Lnet/minecraft/network/protocol/Packet;Lio/netty/buffer/ByteBuf;)V f26e675057517bbf");
        SHAPES.put(NET + "CompressionEncoder", "encode (" + CTX + "Lio/netty/buffer/ByteBuf;Lio/netty/buffer/ByteBuf;)V 4a63bafbd3a10f03 790efdfddc123170");
        SHAPES.put(NET + "Varint21LengthFieldPrepender", "encode (" + CTX + "Lio/netty/buffer/ByteBuf;Lio/netty/buffer/ByteBuf;)V ec9516c1b77428b6");
        SHAPES.put("net/neoforged/neoforge/network/filters/GenericPacketSplitter", "encode (" + CTX + "Lnet/minecraft/network/protocol/Packet;Ljava/util/List;)V b3f5f79596553486");
    }

    @Override public String id() { return "net-protocol.batch"; }

    @Override public boolean wants(String name, byte[] bytes) { return SHAPES.containsKey(name); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        String simple = name.substring(name.lastIndexOf('/') + 1);
        String[] p = SHAPES.get(name).split(" ");
        if (!Arrays.asList(p).subList(2, p.length).contains(ShapeHash.ofMethod(in, p[0], p[1]))) {
            String why = simple + "." + p[0] + " is not the code the batch was ported from";
            if (!simple.equals("GenericPacketSplitter")) Wire.refuse(why); // an unproved splitter only keeps its own connections stock
            return new ZipSwap.Result(null, why);
        }
        ClassNode c = Hooks.node(in);
        for (MethodNode m : c.methods) // a mod's own write or flush would be skipped
            if (m.name.equals("write") || m.name.equals("flush") || m.name.equals("close") || m.name.equals("disconnect") || m.name.equals("handlerRemoved") || name.equals(UNPACKER) && m.name.equals("<clinit>")) {
                String why = simple + " declares " + m.name;
                if (!simple.equals("GenericPacketSplitter")) Wire.refuse(why);
                return new ZipSwap.Result(null, why);
            }
        Wire.proved(simple);
        if (!name.equals(UNPACKER)) return new ZipSwap.Result(in, "shape proved unchanged");
        if ((c.version & 0xffff) < Opcodes.V9) { Wire.refuse("before Java 9"); return new ZipSwap.Result(null, "before Java 9"); }
        c.fields.add(new FieldNode(Opcodes.ACC_PUBLIC | Opcodes.ACC_SYNTHETIC, "mchyper$wire", "Ljava/lang/Object;", null, null));
        c.fields.add(new FieldNode(Opcodes.ACC_PRIVATE | Opcodes.ACC_STATIC | Opcodes.ACC_FINAL | Opcodes.ACC_SYNTHETIC, ON, "Z", null, null));
        MethodNode init = new MethodNode(Opcodes.ACC_STATIC, "<clinit>", "()V", null, null);
        init.visitMethodInsn(Opcodes.INVOKESTATIC, "java/lang/invoke/MethodHandles", "lookup", "()Ljava/lang/invoke/MethodHandles$Lookup;", false);
        init.visitMethodInsn(Opcodes.INVOKESTATIC, "mchyper/bridge/Wire", "define", "(Ljava/lang/invoke/MethodHandles$Lookup;)Z", false);
        init.visitFieldInsn(Opcodes.PUTSTATIC, UNPACKER, ON, "Z");
        init.visitInsn(Opcodes.RETURN);
        c.methods.add(init);
        c.methods.add(before(c, "write", "(" + CTX + "Ljava/lang/Object;" + PROMISE + ")V", null));
        c.methods.add(before(c, "flush", "(" + CTX + ")V", "drain"));
        c.methods.add(before(c, "close", "(" + CTX + PROMISE + ")V", "drain"));
        c.methods.add(before(c, "disconnect", "(" + CTX + PROMISE + ")V", "drain"));
        c.methods.add(before(c, "handlerRemoved", "(" + CTX + ")V", "removed"));
        ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
        c.accept(w);
        return new ZipSwap.Result(w.toByteArray(), "packets are encoded once, and Blood frames and compresses a whole batch; shadow-verified at run time");
    }

    /** An override that first calls the batch, then the method it overrides; {@code write} skips that when the batch took the packet. */
    private static MethodNode before(ClassNode c, String name, String desc, String call) {
        MethodNode m = new MethodNode(Opcodes.ACC_PUBLIC, name, desc, null, new String[] { "java/lang/Exception" });
        Label stock = new Label();
        m.visitFieldInsn(Opcodes.GETSTATIC, UNPACKER, ON, "Z");
        m.visitJumpInsn(Opcodes.IFEQ, stock);
        m.visitVarInsn(Opcodes.ALOAD, 0);
        if (call != null) m.visitMethodInsn(Opcodes.INVOKESTATIC, BATCH, call, "(L" + UNPACKER + ";)V", false);
        else {
            for (int i = 1; i <= 3; i++) m.visitVarInsn(Opcodes.ALOAD, i);
            m.visitMethodInsn(Opcodes.INVOKESTATIC, BATCH, "write", "(L" + UNPACKER + ";" + CTX + "Ljava/lang/Object;" + PROMISE + ")Z", false);
            m.visitJumpInsn(Opcodes.IFEQ, stock);
            m.visitInsn(Opcodes.RETURN);
        }
        m.visitLabel(stock);
        m.visitFrame(Opcodes.F_SAME, 0, null, 0, null);
        int n = Type.getArgumentTypes(desc).length;
        for (int i = 0; i <= n; i++) m.visitVarInsn(Opcodes.ALOAD, i);
        m.visitMethodInsn(Opcodes.INVOKESPECIAL, c.superName, name, desc, false);
        m.visitInsn(Opcodes.RETURN);
        return m;
    }
}
