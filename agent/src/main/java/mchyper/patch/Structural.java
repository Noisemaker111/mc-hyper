// Version-neutral, mapping-neutral structural bytecode discovery for shared Blood engine kernels.
// Replaces hardcoded 1.21.1 class/method/field names and ShapeHash hex strings with algebraic/structural proofs on ASM ClassNodes,
// so the identical drop-in jar works across 1.12.2 (Forge/SRG/MCP), 1.20.1 (Forge/Fabric), and 1.21.1 (NeoForge/Fabric).
package mchyper.patch;

import java.util.*;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class Structural implements Opcodes {
    public static final long LCG_MULT = 6364136223846793005L;
    public static final long LCG_ADD = 1442695040888963407L;

    private Structural() {}

    /** Discovered biome Voronoi zoom method/field names in any version or mapping. */
    public static final class ZoomSpec {
        public final String seedField;
        public final String sourceField;
        public final String sourceDesc;
        public final String sourceOwner;
        public final String getNoiseBiomeName;
        public final String getNoiseBiomeDesc;
        public final boolean sourceInterface;
        public final String posOwner;
        public final String getX, getY, getZ;
        public final MethodNode getBiome;

        ZoomSpec(String seedField, String sourceField, String sourceDesc, String sourceOwner,
                 String getNoiseBiomeName, String getNoiseBiomeDesc, boolean sourceInterface,
                 String posOwner, String getX, String getY, String getZ, MethodNode getBiome) {
            this.seedField = seedField;
            this.sourceField = sourceField;
            this.sourceDesc = sourceDesc;
            this.sourceOwner = sourceOwner;
            this.getNoiseBiomeName = getNoiseBiomeName;
            this.getNoiseBiomeDesc = getNoiseBiomeDesc;
            this.sourceInterface = sourceInterface;
            this.posOwner = posOwner;
            this.getX = getX;
            this.getY = getY;
            this.getZ = getZ;
            this.getBiome = getBiome;
        }
    }

    /** Discovered AABB/AxisAlignedBB 6-double field layout and intersects methods (1.12.2, 1.20.1, 1.21.1, any mapping). */
    public static final class AabbSpec {
        public final String className;
        public final String minX, minY, minZ, maxX, maxY, maxZ;
        public final MethodNode intersects6;
        public final MethodNode intersectsBox;

        AabbSpec(String className, String minX, String minY, String minZ, String maxX, String maxY, String maxZ,
                 MethodNode intersects6, MethodNode intersectsBox) {
            this.className = className;
            this.minX = minX; this.minY = minY; this.minZ = minZ;
            this.maxX = maxX; this.maxY = maxY; this.maxZ = maxZ;
            this.intersects6 = intersects6;
            this.intersectsBox = intersectsBox;
        }
    }

    /** True when `m` is `LinearCongruentialGenerator.next(long, long)`: `v * (v * LCG_MULT + LCG_ADD) + add`. */
    public static boolean isLcgNext(MethodNode m) {
        if ((m.access & ACC_STATIC) == 0 || !"(JJ)J".equals(m.desc)) return false;
        boolean hasMult = false, hasAdd = false;
        int muls = 0, adds = 0;
        for (AbstractInsnNode i = m.instructions.getFirst(); i != null; i = i.getNext()) {
            int op = i.getOpcode();
            if (op < 0) continue;
            if (i instanceof MethodInsnNode || i instanceof FieldInsnNode || i instanceof InvokeDynamicInsnNode) return false;
            if (i instanceof LdcInsnNode) {
                Object c = ((LdcInsnNode) i).cst;
                if (Long.valueOf(LCG_MULT).equals(c)) hasMult = true;
                if (Long.valueOf(LCG_ADD).equals(c)) hasAdd = true;
            } else if (op == LMUL) muls++;
            else if (op == LADD) adds++;
        }
        return hasMult && hasAdd && muls == 2 && adds == 2;
    }

    /** True when `m` is `BiomeManager.getFiddle(long)` (`(((v >> 24) & 1023) / 1024.0 - 0.5) * 0.9`). */
    public static boolean isZoomFiddle(MethodNode m) {
        if ((m.access & ACC_STATIC) == 0 || !"(J)D".equals(m.desc)) return false;
        boolean has1024 = false, hasHalf = false, has09 = false, hasShift24 = false;
        for (AbstractInsnNode i = m.instructions.getFirst(); i != null; i = i.getNext()) {
            int op = i.getOpcode();
            if (op < 0) continue;
            if (i instanceof FieldInsnNode || i instanceof InvokeDynamicInsnNode) return false;
            if (i instanceof MethodInsnNode) {
                MethodInsnNode call = (MethodInsnNode) i;
                if (!call.owner.equals("java/lang/Math") || !call.name.equals("floorMod")) return false;
            }
            if (i instanceof LdcInsnNode) {
                Object c = ((LdcInsnNode) i).cst;
                if (Double.valueOf(1024.0).equals(c)) has1024 = true;
                else if (Double.valueOf(0.5).equals(c)) hasHalf = true;
                else if (Double.valueOf(0.9).equals(c)) has09 = true;
            } else if (i instanceof IntInsnNode && ((IntInsnNode) i).operand == 24) {
                hasShift24 = true;
            }
        }
        return has1024 && hasHalf && has09 && hasShift24;
    }

    /** True when `m` is `BiomeManager.getFiddledDistance(JIIIDDD)D` calling LCG `(JJ)J` 8 times and `fiddle(J)D` 3 times. */
    public static boolean isZoomDistance(ClassNode c, MethodNode m, String fiddleName) {
        if ((m.access & ACC_STATIC) == 0 || !"(JIIIDDD)D".equals(m.desc)) return false;
        int lcgCalls = 0, fiddleCalls = 0;
        for (AbstractInsnNode i = m.instructions.getFirst(); i != null; i = i.getNext()) {
            int op = i.getOpcode();
            if (op < 0) continue;
            if (i instanceof FieldInsnNode || i instanceof InvokeDynamicInsnNode) return false;
            if (i instanceof MethodInsnNode) {
                MethodInsnNode call = (MethodInsnNode) i;
                if (call.desc.equals("(JJ)J")) lcgCalls++;
                else if (call.owner.equals(c.name) && call.name.equals(fiddleName) && call.desc.equals("(J)D")) fiddleCalls++;
                else if (call.desc.equals("(D)D")) { /* Mth.square / helper */ }
                else return false;
            }
        }
        return lcgCalls == 8 && fiddleCalls == 3;
    }

    /** Discovers `BiomeManager` structurally in any version (1.18–1.21.1+) and any mapping (Mojang/Intermediary/SRG). */
    public static ZoomSpec findZoom(ClassNode c) {
        MethodNode fiddle = null, dist = null;
        for (MethodNode m : c.methods) if (isZoomFiddle(m)) { fiddle = m; break; }
        if (fiddle == null) return null;
        for (MethodNode m : c.methods) if (isZoomDistance(c, m, fiddle.name)) { dist = m; break; }
        if (dist == null) return null;

        for (MethodNode m : c.methods) {
            if ((m.access & (ACC_STATIC | ACC_ABSTRACT)) != 0) continue;
            Type[] args = Type.getArgumentTypes(m.desc);
            Type ret = Type.getReturnType(m.desc);
            if (args.length != 1 || args[0].getSort() != Type.OBJECT || ret.getSort() != Type.OBJECT) continue;
            String posOwner = args[0].getInternalName();
            String seedField = null, sourceField = null, sourceDesc = null, sourceOwner = null;
            String getNoiseBiomeName = null, getNoiseBiomeDesc = null;
            boolean sourceItf = false, callsDist = false, foreign = false;
            List<String> posGetters = new ArrayList<String>();
            for (AbstractInsnNode i = m.instructions.getFirst(); i != null; i = i.getNext()) {
                if (i instanceof FieldInsnNode && i.getOpcode() == GETFIELD) {
                    FieldInsnNode f = (FieldInsnNode) i;
                    if (f.owner.equals(c.name) && f.desc.equals("J")) seedField = f.name;
                    else if (f.owner.equals(c.name) && f.desc.startsWith("L")) { sourceField = f.name; sourceDesc = f.desc; }
                } else if (i instanceof MethodInsnNode) {
                    MethodInsnNode call = (MethodInsnNode) i;
                    if (call.owner.equals(c.name) && call.name.equals(dist.name) && call.desc.equals(dist.desc)) {
                        callsDist = true;
                    } else if (call.desc.equals("()I") && (call.owner.equals(posOwner) || posGetters.size() < 3)) {
                        posGetters.add(call.name);
                        posOwner = call.owner;
                    } else if (call.desc.equals("(III)" + ret.getDescriptor())) {
                        sourceOwner = call.owner;
                        getNoiseBiomeName = call.name;
                        getNoiseBiomeDesc = call.desc;
                        sourceItf = call.itf;
                    } else {
                        foreign = true;
                    }
                }
            }
            if (!foreign && callsDist && seedField != null && sourceField != null && getNoiseBiomeName != null && posGetters.size() == 3) {
                return new ZoomSpec(seedField, sourceField, sourceDesc, sourceOwner, getNoiseBiomeName, getNoiseBiomeDesc, sourceItf,
                    posOwner, posGetters.get(0), posGetters.get(1), posGetters.get(2), m);
            }
        }
        return null;
    }

    /** Discovers AABB / AxisAlignedBB (`intersects(DDDDDD)Z` + 6 double bounds fields) structurally across 1.12.2, 1.20.1, 1.21.1. */
    public static AabbSpec findAabb(ClassNode c) {
        int doubleFields = 0;
        for (FieldNode f : c.fields) if ((f.access & ACC_STATIC) == 0 && "D".equals(f.desc)) doubleFields++;
        if (doubleFields != 6) return null;
        MethodNode m6 = null, mBox = null;
        String[] order = null;
        for (MethodNode m : c.methods) {
            if ((m.access & (ACC_STATIC | ACC_ABSTRACT)) != 0) continue;
            if ("(DDDDDD)Z".equals(m.desc)) {
                List<String> fields = new ArrayList<String>();
                int cmps = 0;
                boolean bad = false;
                for (AbstractInsnNode i = m.instructions.getFirst(); i != null; i = i.getNext()) {
                    int op = i.getOpcode();
                    if (op < 0) continue;
                    if (i instanceof MethodInsnNode || i instanceof InvokeDynamicInsnNode) { bad = true; break; }
                    if (i instanceof FieldInsnNode && op == GETFIELD && ((FieldInsnNode) i).owner.equals(c.name) && "D".equals(((FieldInsnNode) i).desc)) {
                        fields.add(((FieldInsnNode) i).name);
                    } else if (op == DCMPG || op == DCMPL) {
                        cmps++;
                    }
                }
                if (!bad && cmps == 6 && fields.size() == 6) {
                    m6 = m;
                    // Vanilla order: minX < x1 && maxX > x0 && minY < y1 && maxY > y0 && minZ < z1 && maxZ > z0
                    order = new String[] { fields.get(0), fields.get(2), fields.get(4), fields.get(1), fields.get(3), fields.get(5) };
                }
            }
        }
        if (m6 == null) return null;
        String boxDesc = "(L" + c.name + ";)Z";
        for (MethodNode m : c.methods) {
            if ((m.access & (ACC_STATIC | ACC_ABSTRACT)) != 0 || !boxDesc.equals(m.desc)) continue;
            boolean calls6 = false;
            int fields = 0, cmps = 0;
            for (AbstractInsnNode i = m.instructions.getFirst(); i != null; i = i.getNext()) {
                if (i instanceof MethodInsnNode && ((MethodInsnNode) i).owner.equals(c.name) && ((MethodInsnNode) i).name.equals(m6.name) && "(DDDDDD)Z".equals(((MethodInsnNode) i).desc)) calls6 = true;
                else if (i instanceof FieldInsnNode && i.getOpcode() == GETFIELD && "D".equals(((FieldInsnNode) i).desc)) fields++;
                else if (i.getOpcode() == DCMPG || i.getOpcode() == DCMPL) cmps++;
            }
            if (calls6 || (fields == 12 && cmps == 6)) { mBox = m; break; }
        }
        return new AabbSpec(c.name, order[0], order[1], order[2], order[3], order[4], order[5], m6, mBox);
    }

    /** True when `c` structurally matches Minecraft's `Cursor3D` (`<init>(IIIIII)V`, `advance()Z`, `getNextType()I`). */
    public static boolean isCursor3D(ClassNode c) {
        boolean hasInit = false, hasAdvance = false, hasType = false;
        for (MethodNode m : c.methods) {
            if ("<init>".equals(m.name) && "(IIIIII)V".equals(m.desc)) hasInit = true;
            else if ((m.access & ACC_STATIC) == 0 && "()Z".equals(m.desc)) {
                int gets = 0, puts = 0;
                for (AbstractInsnNode i = m.instructions.getFirst(); i != null; i = i.getNext()) {
                    if (i.getOpcode() == GETFIELD) gets++;
                    else if (i.getOpcode() == PUTFIELD) puts++;
                }
                if (gets >= 4 && puts >= 1) hasAdvance = true;
            } else if ((m.access & ACC_STATIC) == 0 && "()I".equals(m.desc)) {
                int branches = 0;
                for (AbstractInsnNode i = m.instructions.getFirst(); i != null; i = i.getNext()) {
                    if (i instanceof JumpInsnNode) branches++;
                }
                if (branches >= 4) hasType = true;
            }
        }
        return hasInit && hasAdvance && hasType;
    }

    /** Finds `PalettedContainer`'s `set`/`getAndSet`/`get` methods structurally across 1.20.1 & 1.21.1 (Mojang & Intermediary). */
    public static boolean isPalettedContainer(ClassNode c) {
        boolean hasGet = false, hasSet = false, hasGetAndSet = false;
        for (MethodNode m : c.methods) {
            if ((m.access & (ACC_STATIC | ACC_ABSTRACT)) != 0) continue;
            if ("(I)Ljava/lang/Object;".equals(m.desc)) hasGet = true;
            else if ("(ILjava/lang/Object;)V".equals(m.desc)) hasSet = true;
            else if ("(ILjava/lang/Object;)Ljava/lang/Object;".equals(m.desc)) hasGetAndSet = true;
        }
        return hasGet && hasSet && hasGetAndSet;
    }

    /** Returns true if `m` is neither overwritten by a mixin nor invokes any `@MixinMerged` hook method on `c`. */
    public static boolean hasNoMixin(ClassNode c, MethodNode m) {
        if (Hooks.mixinOf(m) != null) return false;
        for (AbstractInsnNode i = m.instructions.getFirst(); i != null; i = i.getNext()) {
            if (i instanceof MethodInsnNode) {
                MethodInsnNode call = (MethodInsnNode) i;
                if (call.owner.equals(c.name)) {
                    MethodNode target = Hooks.method(c, call.name, call.desc);
                    if (target != null && Hooks.mixinOf(target) != null) return false;
                }
            }
        }
        return true;
    }
}
