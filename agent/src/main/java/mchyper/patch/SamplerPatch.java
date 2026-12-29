// Family "worldgen-chunks.biome-sampler": routes Climate.Sampler.sample(qx, qy, qz) through bridge/BiomeSampler, which compiles the six climate
// density functions into terrain.blood and evaluates each 4x4x4 quart section in one SIMD call. Stays stock if any mod hooks sample().
package mchyper.patch;

import mchyper.bridge.BiomeSampler;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class SamplerPatch extends FamilyPatch implements Opcodes {
    private static final String SAMPLER = "net/minecraft/world/level/biome/Climate$Sampler",
        TARGET = "net/minecraft/world/level/biome/Climate$TargetPoint",
        SAMPLE_DESC = "(III)L" + TARGET + ";",
        IFACE = "mchyper/bridge/ClimateSampler",
        BRIDGE = "mchyper/bridge/BiomeSampler",
        DF = "net/minecraft/world/level/levelgen/DensityFunction",
        QUART = "net/minecraft/core/QuartPos",
        CLIMATE = "net/minecraft/world/level/biome/Climate";

    @Override public String id() { return BiomeSampler.ID; }

    @Override public boolean wants(String name, byte[] bytes) { return name.equals(SAMPLER); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] bytes) {
        ClassNode c = new ClassNode();
        new ClassReader(bytes).accept(c, ClassReader.EXPAND_FRAMES);
        MethodNode m = Hooks.method(c, "sample", SAMPLE_DESC);
        if (m == null || (m.access & (ACC_STATIC | ACC_ABSTRACT)) != 0) return new ZipSwap.Result(null, "no sample(III)TargetPoint method");
        int computes = 0, targets = 0;
        for (AbstractInsnNode i = m.instructions.getFirst(); i != null; i = i.getNext()) {
            if (!(i instanceof MethodInsnNode)) continue;
            MethodInsnNode call = (MethodInsnNode) i;
            if (call.owner.equals(QUART) && call.name.equals("toBlock") && call.desc.equals("(I)I")) continue;
            if (call.owner.equals(DF + "$SinglePointContext") && call.name.equals("<init>") && call.desc.equals("(III)V")) continue;
            if (call.owner.equals(DF) && call.name.equals("compute")) { computes++; continue; }
            if (call.owner.equals(CLIMATE) && call.name.equals("target") && call.desc.equals("(FFFFFF)L" + TARGET + ";")) { targets++; continue; }
            return new ZipSwap.Result(null, "sample calls " + call.owner + "." + call.name + call.desc);
        }
        if (computes != 6 || targets != 1) return new ZipSwap.Result(null, "sample has " + computes + " compute calls and " + targets + " target calls");

        c.interfaces.add(IFACE);
        c.fields.add(new FieldNode(ACC_PRIVATE | ACC_TRANSIENT | ACC_SYNTHETIC, "mchyper$compiled", "Ljava/lang/Object;", null, null));

        // Rename original sample -> private mchyper$sample
        m.name = "mchyper$sample";
        m.access = (m.access & ~(ACC_PUBLIC | ACC_PROTECTED)) | ACC_PRIVATE | ACC_SYNTHETIC;

        // Bridge accessor: mchyper$stock(III)Object
        MethodNode stock = new MethodNode(ASM9, ACC_PUBLIC | ACC_SYNTHETIC, "mchyper$stock", "(III)Ljava/lang/Object;", null, null);
        stock.visitVarInsn(ALOAD, 0);
        stock.visitVarInsn(ILOAD, 1);
        stock.visitVarInsn(ILOAD, 2);
        stock.visitVarInsn(ILOAD, 3);
        stock.visitMethodInsn(INVOKESPECIAL, SAMPLER, "mchyper$sample", SAMPLE_DESC, false);
        stock.visitInsn(ARETURN);
        stock.visitMaxs(4, 4);
        c.methods.add(stock);

        // Getter & setter for mchyper$compiled
        MethodNode get = new MethodNode(ASM9, ACC_PUBLIC | ACC_SYNTHETIC, "mchyper$compiled", "()Ljava/lang/Object;", null, null);
        get.visitVarInsn(ALOAD, 0);
        get.visitFieldInsn(GETFIELD, SAMPLER, "mchyper$compiled", "Ljava/lang/Object;");
        get.visitInsn(ARETURN);
        get.visitMaxs(1, 1);
        c.methods.add(get);

        MethodNode set = new MethodNode(ASM9, ACC_PUBLIC | ACC_SYNTHETIC, "mchyper$compiled", "(Ljava/lang/Object;)V", null, null);
        set.visitVarInsn(ALOAD, 0);
        set.visitVarInsn(ALOAD, 1);
        set.visitFieldInsn(PUTFIELD, SAMPLER, "mchyper$compiled", "Ljava/lang/Object;");
        set.visitInsn(RETURN);
        set.visitMaxs(2, 2);
        c.methods.add(set);

        // Replacement sample(III)TargetPoint: calls BiomeSampler.sample() -> long[7] and constructs TargetPoint directly (no MethodHandle).
        MethodNode wrap = new MethodNode(ASM9, ACC_PUBLIC, "sample", SAMPLE_DESC, null, null);
        Label fallback = new Label(), fast = new Label();
        wrap.visitVarInsn(ALOAD, 0);
        wrap.visitVarInsn(ILOAD, 1);
        wrap.visitVarInsn(ILOAD, 2);
        wrap.visitVarInsn(ILOAD, 3);
        wrap.visitMethodInsn(INVOKESTATIC, BRIDGE, "sample", "(L" + IFACE + ";III)[J", false);
        wrap.visitInsn(DUP);
        wrap.visitJumpInsn(IFNULL, fallback);
        wrap.visitVarInsn(ASTORE, 4);
        wrap.visitTypeInsn(NEW, TARGET);
        wrap.visitInsn(DUP);
        for (int k = 0; k < 6; k++) {
            wrap.visitVarInsn(ALOAD, 4);
            wrap.visitInsn(ICONST_0 + k);
            wrap.visitInsn(LALOAD);
        }
        wrap.visitMethodInsn(INVOKESPECIAL, TARGET, "<init>", "(JJJJJJ)V", false);
        wrap.visitVarInsn(ALOAD, 4);
        wrap.visitIntInsn(BIPUSH, 6);
        wrap.visitInsn(LALOAD);
        wrap.visitInsn(LCONST_0);
        wrap.visitInsn(LCMP);
        wrap.visitJumpInsn(IFEQ, fast);
        wrap.visitVarInsn(ASTORE, 5);
        wrap.visitVarInsn(ALOAD, 0);
        wrap.visitVarInsn(ILOAD, 1);
        wrap.visitVarInsn(ILOAD, 2);
        wrap.visitVarInsn(ILOAD, 3);
        wrap.visitVarInsn(ALOAD, 5);
        wrap.visitMethodInsn(INVOKESTATIC, BRIDGE, "check", "(L" + IFACE + ";IIILjava/lang/Object;)Ljava/lang/Object;", false);
        wrap.visitTypeInsn(CHECKCAST, TARGET);
        wrap.visitInsn(ARETURN);
        wrap.visitLabel(fast);
        wrap.visitFrame(F_NEW, 5, new Object[]{SAMPLER, INTEGER, INTEGER, INTEGER, "[J"}, 1, new Object[]{TARGET});
        wrap.visitInsn(ARETURN);
        wrap.visitLabel(fallback);
        wrap.visitFrame(F_NEW, 4, new Object[]{SAMPLER, INTEGER, INTEGER, INTEGER}, 1, new Object[]{"[J"});
        wrap.visitInsn(POP);
        wrap.visitVarInsn(ALOAD, 0);
        wrap.visitVarInsn(ILOAD, 1);
        wrap.visitVarInsn(ILOAD, 2);
        wrap.visitVarInsn(ILOAD, 3);
        wrap.visitMethodInsn(INVOKESPECIAL, SAMPLER, "mchyper$sample", SAMPLE_DESC, false);
        wrap.visitInsn(ARETURN);
        wrap.visitMaxs(16, 6);
        c.methods.add(wrap);

        ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
        c.accept(w);
        return new ZipSwap.Result(w.toByteArray(), "6 climate density functions batched 2D@16/chunk + 3D@64/section in Blood; proved bit-exact and shadow-verified at run time");
    }
}
