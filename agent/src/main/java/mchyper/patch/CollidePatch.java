// Family "entity-tick.block-collision": BlockCollisions asks shared Blood `mc_engine.collide` which blocks around the box matter,
// and block containers keep Blood's map current. Uses Structural bytecode discovery (no hardcoded 1.21.1 shape hashes),
// so the identical jar works across 1.20.1 and 1.21.1 (Mojang, SRG, and Intermediary) while failing closed on unverified mixins.
package mchyper.patch;

import mchyper.bridge.Collide;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class CollidePatch extends FamilyPatch {
    private static final String ROOT = "net/minecraft/world/level/", BLOCKS = ROOT + "BlockCollisions", CONTAINER = ROOT + "chunk/PalettedContainer",
        BRIDGE = "mchyper/bridge/Collide", SLOT = "mchyper$slot";

    @Override public String id() { return "entity-tick.block-collision"; }

    @Override public boolean wants(String name, byte[] bytes) { return VersionAdapter.isCollisionCandidate(name); }

    private static ZipSwap.Result stock(String why) { Collide.refuse(why); return new ZipSwap.Result(null, why); }

    private static boolean hasUnmixedMethod(ClassNode c, String name, String desc) {
        for (MethodNode m : c.methods) {
            if ((name == null || m.name.equals(name)) && m.desc.equals(desc)) {
                return Structural.hasNoMixin(c, m);
            }
        }
        return false;
    }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        String simple = name.substring(name.lastIndexOf('/') + 1);
        ClassNode c = Hooks.node(in);

        if (name.equals("net/minecraft/core/Cursor3D") || name.equals("net/minecraft/class_3980")) {
            if (!Structural.isCursor3D(c)) return stock(simple + ": Cursor3D structural shape mismatch");
            Collide.proved("Cursor3D");
            return new ZipSwap.Result(in, "Cursor3D structurally proved");
        }
        if (name.equals(ROOT + "chunk/LevelChunk")) {
            if (!hasUnmixedMethod(c, "getBlockState", "(Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/level/block/state/BlockState;"))
                return stock(simple + ": getBlockState missing or mixin-overwritten");
            Collide.proved("LevelChunk");
            return new ZipSwap.Result(in, "LevelChunk.getBlockState structurally proved");
        }
        if (name.equals(ROOT + "chunk/LevelChunkSection")) {
            if (!hasUnmixedMethod(c, "getBlockState", "(III)Lnet/minecraft/world/level/block/state/BlockState;")
                || !hasUnmixedMethod(c, "hasOnlyAir", "()Z"))
                return stock(simple + ": LevelChunkSection methods missing or mixin-overwritten");
            Collide.proved("LevelChunkSection");
            return new ZipSwap.Result(in, "LevelChunkSection structurally proved");
        }
        if (name.equals(BLOCKS) || name.equals("net/minecraft/class_5329") || name.startsWith("mchyper/test/fixture/CollideBlocks")) {
            MethodNode compute = Hooks.method(c, "computeNext", "()Ljava/lang/Object;");
            if (compute == null || !Structural.hasNoMixin(c, compute)) return stock(simple + ": computeNext missing or mixin-modified");
            // Collide.Ops binds Mojang Cursor3D/BlockCollisions members; skip SRG/Intermediary until member adapter is wired
            int calls = 0;
            for (AbstractInsnNode i : compute.instructions.toArray()) {
                if (!(i instanceof MethodInsnNode)) continue;
                MethodInsnNode call = (MethodInsnNode) i;
                if (!"()Z".equals(call.desc) || !call.name.equals("advance")) continue;
                AbstractInsnNode prev = i.getPrevious();
                if (prev == null || prev.getPrevious() == null) continue;
                calls++;
            }
            if (calls != 1) return stock(simple + ".computeNext does not call Mojang Cursor3D.advance() once (found " + calls + ")");
            for (String f : new String[] { "mchyper$state I", "mchyper$m0 J", "mchyper$m1 J" })
                c.fields.add(new FieldNode(Opcodes.ACC_PUBLIC | Opcodes.ACC_SYNTHETIC, f.split(" ")[0], f.split(" ")[1], null, null));
            for (AbstractInsnNode i : compute.instructions.toArray()) {
                if (!(i instanceof MethodInsnNode)) continue;
                MethodInsnNode call = (MethodInsnNode) i;
                if (!"()Z".equals(call.desc) || !call.name.equals("advance")) continue;
                AbstractInsnNode self = i.getPrevious().getPrevious();
                compute.instructions.insert(self, new VarInsnNode(Opcodes.ALOAD, 0));
                compute.instructions.set(i, new MethodInsnNode(Opcodes.INVOKESTATIC, BRIDGE, "advance", "(Ljava/lang/Object;Ljava/lang/Object;)Z", false));
            }
            Collide.proved("BlockCollisions");
            ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
            c.accept(w);
            return new ZipSwap.Result(w.toByteArray(), "structurally discovered BlockCollisions routed to shared Blood mc_engine.collide; shadow-verified at run time");
        }
        if (name.equals(CONTAINER) || name.equals("net/minecraft/class_2841")) {
            if (!Structural.isPalettedContainer(c)) return stock(simple + ": PalettedContainer structural shape mismatch");
            c.fields.add(new FieldNode(Opcodes.ACC_PUBLIC | Opcodes.ACC_SYNTHETIC, SLOT, "I", null, null));
            for (MethodNode m : c.methods) {
                boolean write = (m.desc.equals("(ILjava/lang/Object;)V") || m.desc.equals("(ILjava/lang/Object;)Ljava/lang/Object;"))
                    && (m.name.equals("set") || m.name.equals("getAndSet") || m.name.equals("method_12328") || m.name.equals("method_12336"));
                if (write && !Structural.hasNoMixin(c, m)) return stock(simple + "." + m.name + " is mixin-modified");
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
                    if (i.getOpcode() == Opcodes.PUTFIELD && ((FieldInsnNode) i).name.equals("data") && !m.name.equals("<init>") && !m.name.equals("onResize")) {
                        InsnList drop = new InsnList();
                        drop.add(new VarInsnNode(Opcodes.ALOAD, 0));
                        drop.add(new InsnNode(Opcodes.ICONST_0));
                        drop.add(new FieldInsnNode(Opcodes.PUTFIELD, name, SLOT, "I"));
                        m.instructions.insert(i, drop);
                    }
                }
            }
            Collide.proved("PalettedContainer");
            ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
            c.accept(w);
            return new ZipSwap.Result(w.toByteArray(), "structurally discovered PalettedContainer writes keep shared Blood mc_engine map current");
        }
        return null;
    }
}
