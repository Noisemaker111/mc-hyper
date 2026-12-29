// Family "worldgen-chunks.biome-corner": the corner a block's biome comes from is picked in shared Blood `mc_engine.zoom_corner`.
// Uses Structural bytecode discovery (LCG 6364136223846793005L + fiddle constants) instead of hardcoded 1.21.1 shape hashes,
// so the identical jar works across 1.20.1 and 1.21.1 on Forge, NeoForge, and Fabric (Mojang, SRG, and Intermediary mappings).
package mchyper.patch;

import mchyper.bridge.Zooms;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class ZoomPatch extends FamilyPatch implements Opcodes {
    static {
        Zooms.PART.needed = 2; // LCG + BiomeManager
    }

    @Override public String id() { return Zooms.PART.id(); }

    @Override public boolean wants(String name, byte[] bytes) { return VersionAdapter.isBiomeZoomCandidate(name); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        try {
            ClassNode c = Hooks.node(in);
            // 1. Check for LinearCongruentialGenerator.next(JJ)J structurally
            for (MethodNode m : c.methods) {
                if (Structural.isLcgNext(m) && Structural.hasNoMixin(c, m)) {
                    Zooms.PART.proved(name);
                    return new ZipSwap.Result(in, "LCG next(JJ)J structurally proved");
                }
            }
            // 2. Check for BiomeManager (getFiddle + getFiddledDistance + getBiome) structurally
            Structural.ZoomSpec spec = Structural.findZoom(c);
            if (spec == null) return null;
            if (!Structural.hasNoMixin(c, spec.getBiome)) throw new Exception("getBiome is modified by a mixin");

            MethodNode m = spec.getBiome;
            int at = m.maxLocals; // x, y, z less two, then the corner
            InsnList l = new InsnList();
            LabelNode go = new LabelNode();
            l.add(new VarInsnNode(ALOAD, 0));
            l.add(new FieldInsnNode(GETFIELD, c.name, spec.seedField, "J"));
            String[] getters = new String[] { spec.getX, spec.getY, spec.getZ };
            for (int k = 0; k < 3; k++) {
                l.add(new VarInsnNode(ALOAD, 1));
                l.add(new MethodInsnNode(INVOKEVIRTUAL, spec.posOwner, getters[k], "()I", false));
                l.add(new InsnNode(ICONST_2));
                l.add(new InsnNode(ISUB));
                l.add(new InsnNode(DUP));
                l.add(new VarInsnNode(ISTORE, at + k));
            }
            l.add(new MethodInsnNode(INVOKESTATIC, "mchyper/bridge/Zooms", "corner", "(JIII)I", false));
            l.add(new InsnNode(DUP));
            l.add(new VarInsnNode(ISTORE, at + 3));
            l.add(new JumpInsnNode(IFLT, go));
            l.add(new VarInsnNode(ALOAD, 0));
            l.add(new FieldInsnNode(GETFIELD, c.name, spec.sourceField, spec.sourceDesc));
            for (int k = 0; k < 3; k++) {
                l.add(new VarInsnNode(ILOAD, at + k));
                l.add(new InsnNode(ICONST_2));
                l.add(new InsnNode(ISHR));
                l.add(new VarInsnNode(ILOAD, at + 3));
                l.add(new InsnNode(ICONST_2 - k));
                l.add(new InsnNode(ISHR));
                l.add(new InsnNode(ICONST_1));
                l.add(new InsnNode(IAND));
                l.add(new InsnNode(IADD));
            }
            l.add(new MethodInsnNode(spec.sourceInterface ? INVOKEINTERFACE : INVOKEVIRTUAL, spec.sourceOwner, spec.getNoiseBiomeName, spec.getNoiseBiomeDesc, spec.sourceInterface));
            l.add(new InsnNode(ARETURN));
            l.add(go);
            l.add(new FrameNode(F_SAME, 0, null, 0, null));
            m.instructions.insert(l);
            m.maxLocals += 4;
            Zooms.PART.proved(name);
            ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
            c.accept(w);
            return new ZipSwap.Result(w.toByteArray(), "biome corner structurally discovered and routed to shared Blood mc_engine.zoom_corner; shadow-verified at run time");
        } catch (Exception e) {
            String why = name.substring(name.lastIndexOf('/') + 1) + ": " + e.getMessage();
            Zooms.PART.refuse(why);
            return new ZipSwap.Result(null, why);
        }
    }
}
