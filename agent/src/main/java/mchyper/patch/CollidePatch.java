// Family "entity-tick.block-collision": BlockCollisions asks Blood which blocks around the box matter (bridge/Collide), and block
// containers keep Blood's map of them current. The kernel is a port, so what it stands in for must have the exact shape it was read from.
package mchyper.patch;

import java.util.*;
import mchyper.bridge.Collide;
import mchyper.map.ShapeHash;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class CollidePatch extends FamilyPatch {
    private static final String ROOT = "net/minecraft/world/level/", BLOCKS = ROOT + "BlockCollisions", CONTAINER = ROOT + "chunk/PalettedContainer",
        BRIDGE = "mchyper/bridge/Collide", SLOT = "mchyper$slot";
    /** Class to "name descriptor hash": each must be present with that hash. */
    private static final Map<String, String[]> SHAPES = new HashMap<String, String[]>();

    static {
        SHAPES.put(BLOCKS, new String[] {
            "getChunk (II)Lnet/minecraft/world/level/BlockGetter; 4172e4b2d32f7358",
            "computeNext ()Ljava/lang/Object; 4e97189508892bc8" });
        SHAPES.put("net/minecraft/core/Cursor3D", new String[] {
            "<init> (IIIIII)V f2c7674ca3ef3210",
            "advance ()Z 9279a9f81c576042",
            "getNextType ()I 350b3458b2bea013" });
        SHAPES.put(ROOT + "chunk/LevelChunk", new String[] { "getBlockState (Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/level/block/state/BlockState; ef8784e9306dc071" });
        SHAPES.put(ROOT + "chunk/LevelChunkSection", new String[] {
            "getBlockState (III)Lnet/minecraft/world/level/block/state/BlockState; 891e5c530645886f",
            "hasOnlyAir ()Z 7f8376cc755a2a63" });
        SHAPES.put(CONTAINER, new String[] {
            "get (I)Ljava/lang/Object; f507fe1f78dc1e96",
            "set (ILjava/lang/Object;)V 8172ce0321bfac25",
            "getAndSet (ILjava/lang/Object;)Ljava/lang/Object; 35d8d55d496a5b9d",
            "onResize (ILjava/lang/Object;)I aeab80a1e462d582" });
    }

    @Override public String id() { return "entity-tick.block-collision"; }

    @Override public boolean wants(String name, byte[] bytes) { return SHAPES.containsKey(name); }

    private static ZipSwap.Result stock(String why) { Collide.refuse(why); return new ZipSwap.Result(null, why); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        String simple = name.substring(name.lastIndexOf('/') + 1);
        for (String want : SHAPES.get(name)) {
            String[] p = want.split(" ");
            if (!p[2].equals(ShapeHash.ofMethod(in, p[0], p[1]))) return stock(simple + "." + p[0] + " is not the code the kernel was ported from");
        }
        ClassNode c = Hooks.node(in);
        if (name.equals(BLOCKS)) {
            for (String f : new String[] { "mchyper$state I", "mchyper$m0 J", "mchyper$m1 J" }) c.fields.add(new FieldNode(Opcodes.ACC_PUBLIC | Opcodes.ACC_SYNTHETIC, f.split(" ")[0], f.split(" ")[1], null, null));
            int calls = 0;
            for (AbstractInsnNode i : Hooks.method(c, "computeNext", "()Ljava/lang/Object;").instructions.toArray()) {
                if (!(i instanceof MethodInsnNode) || !((MethodInsnNode) i).name.equals("advance")) continue;
                // the proved body reads `this.cursor.advance()`: keep `this` under the cursor
                MethodNode m = Hooks.method(c, "computeNext", "()Ljava/lang/Object;");
                AbstractInsnNode self = i.getPrevious().getPrevious();
                m.instructions.insert(self, new VarInsnNode(Opcodes.ALOAD, 0));
                m.instructions.set(i, new MethodInsnNode(Opcodes.INVOKESTATIC, BRIDGE, "advance", "(Ljava/lang/Object;Ljava/lang/Object;)Z", false));
                calls++;
            }
            if (calls != 1) return stock("BlockCollisions.computeNext advances its cursor " + calls + " times");
        } else if (name.equals(CONTAINER)) {
            c.fields.add(new FieldNode(Opcodes.ACC_PUBLIC | Opcodes.ACC_SYNTHETIC, SLOT, "I", null, null));
            for (MethodNode m : c.methods) {
                boolean write = m.name.equals("set") && m.desc.equals("(ILjava/lang/Object;)V") || m.name.equals("getAndSet") && m.desc.equals("(ILjava/lang/Object;)Ljava/lang/Object;");
                for (AbstractInsnNode i : m.instructions.toArray()) {
                    if (write && (i.getOpcode() == Opcodes.RETURN || i.getOpcode() == Opcodes.ARETURN)) {
                        InsnList after = new InsnList();
                        after.add(new VarInsnNode(Opcodes.ALOAD, 0));
                        after.add(new FieldInsnNode(Opcodes.GETFIELD, name, SLOT, "I"));
                        after.add(new VarInsnNode(Opcodes.ILOAD, 1));
                        after.add(new VarInsnNode(Opcodes.ALOAD, 2));
                        after.add(new MethodInsnNode(Opcodes.INVOKESTATIC, BRIDGE, "stored", "(IILjava/lang/Object;)V", false));
                        m.instructions.insertBefore(i, after);
                    }
                    if (!write && i instanceof MethodInsnNode && ((MethodInsnNode) i).owner.equals("net/minecraft/util/BitStorage") && (((MethodInsnNode) i).name.equals("set") || ((MethodInsnNode) i).name.equals("getAndSet")))
                        return stock("PalettedContainer." + m.name + " writes blocks itself");
                    // a whole new content (read from a packet): its map is built again on the next query. onResize keeps the same blocks.
                    if (i.getOpcode() == Opcodes.PUTFIELD && ((FieldInsnNode) i).name.equals("data") && !m.name.equals("<init>") && !m.name.equals("onResize")) {
                        InsnList drop = new InsnList();
                        drop.add(new VarInsnNode(Opcodes.ALOAD, 0));
                        drop.add(new InsnNode(Opcodes.ICONST_0));
                        drop.add(new FieldInsnNode(Opcodes.PUTFIELD, name, SLOT, "I"));
                        m.instructions.insert(i, drop);
                    }
                }
            }
        }
        Collide.proved(simple);
        if (!name.equals(BLOCKS) && !name.equals(CONTAINER)) return new ZipSwap.Result(in, "shape proved unchanged");
        ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
        c.accept(w);
        return new ZipSwap.Result(w.toByteArray(), name.equals(BLOCKS) ? "Blood picks the blocks a collision looks at; shadow-verified at run time" : "block writes keep Blood's map current");
    }
}
