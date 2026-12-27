// Family "section-mesh.buried-blocks": a chunk section's mesher passes over a block between six full ones without asking its model (src/game/.../HyperMesh).
// No Blood: what it saves is the asking. Sodium's renderer is found by the shape of its one call for each block.
package mchyper.patch;

import java.util.*;
import mchyper.bridge.*;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class MeshPatch extends FamilyPatch implements Opcodes {
    private static final String M = "net/minecraft/client/resources/model/", B = "net/minecraft/world/level/block/state/BlockBehaviour$BlockStateBase", STATE = "Lnet/minecraft/world/level/block/state/BlockState;",
        POS = "Lnet/minecraft/core/BlockPos;", SIDE = "Lnet/minecraft/core/Direction;", LEVEL = "Lnet/minecraft/world/level/BlockAndTintGetter;", HYPER = M + "HyperMesh", H = "L" + HYPER + ";", MODEL = "L" + M + "BakedModel;", KEPT = "mchyper$mesh";

    /** Class, or the end of its name, to the methods that must run as their jar has them: "name descriptor", ";;" between them; "*" takes any descriptor. */
    private static final Map<String, String> SHIPPED = new LinkedHashMap<String, String>();
    static {
        SHIPPED.put(B, "canOcclude ()Z;;getFaceOcclusionShape (Lnet/minecraft/world/level/BlockGetter;" + POS + SIDE + ")Lnet/minecraft/world/phys/shapes/VoxelShape;");
        SHIPPED.put(M + "SimpleBakedModel", "getQuads (" + STATE + SIDE + "Lnet/minecraft/util/RandomSource;)Ljava/util/List;");
        SHIPPED.put(M + "WeightedBakedModel", "");
        SHIPPED.put("/BlockRenderer", "renderModel *");
        SHIPPED.put("/BlockOcclusionCache", "shouldDrawSide *");
        SHIPPED.put("/AbstractBlockRenderContext", "isFaceCulled *;;bufferDefaultModel *");
        Meshes.PART.needed = 4; // the last two refuse, and are not in every Sodium
    }

    @Override public String id() { return Meshes.PART.id(); }

    private static String rule(String name) {
        String exact = SHIPPED.get(name);
        if (exact != null || name.startsWith("net/minecraft/") || name.indexOf('/') < 0) return exact;
        return SHIPPED.get(name.substring(name.lastIndexOf('/')));
    }

    @Override public boolean wants(String name, byte[] bytes) { return rule(name) != null; }

    /** The call made once for each block: (model, state, place in the world, place in the section). */
    private static MethodNode renders(ClassNode c) {
        for (MethodNode m : c.methods) if (m.desc.equals("(" + MODEL + STATE + POS + POS + ")V") && (m.access & (ACC_STATIC | ACC_ABSTRACT)) == 0) return m;
        return null;
    }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        try {
            ClassNode c = Hooks.node(in);
            boolean renderer = name.endsWith("/BlockRenderer");
            MethodNode each = renderer ? renders(c) : null;
            if (renderer && each == null) return null; // another mod's class of that name
            for (String one : rule(name).split(";;")) {
                if (one.isEmpty()) continue;
                String[] p = one.split(" ");
                boolean met = false;
                for (MethodNode m : new ArrayList<MethodNode>(c.methods)) {
                    if (!m.name.equals(p[0]) || !(p[1].equals("*") || p[1].equals(m.desc)) || (m.access & ACC_BRIDGE) != 0) continue;
                    met = true;
                    String why = Hooks.shipped(loader, in, name, m.name, m.desc);
                    if (!why.isEmpty()) throw new Exception(why);
                }
                if (!met) throw new Exception(p[0] + " is missing");
            }
            String how = "shape proved unchanged";
            if (name.equals(B)) {
                c.fields.add(new FieldNode(ACC_PUBLIC | ACC_SYNTHETIC | ACC_TRANSIENT, "mchyper$full", "B", null, null));
                c.fields.add(new FieldNode(ACC_PUBLIC | ACC_SYNTHETIC | ACC_TRANSIENT, "mchyper$sides", "Ljava/lang/Object;", null, null));
                how = "a state remembers whether it is a whole block";
            } else if (name.equals(M + "WeightedBakedModel")) {
                for (FieldNode f : c.fields) if (f.name.equals("list")) f.access = f.access & ~(ACC_PRIVATE | ACC_PROTECTED) | ACC_PUBLIC;
                how = "its choices can be read";
            } else if (name.equals(M + "SimpleBakedModel")) AroundPatch.define(c, "HyperMesh", null);
            else if (renderer) how = render(c, each);
            else return new ZipSwap.Result(in, how);
            Meshes.PART.proved(renderer ? "renderer" : name);
            ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
            c.accept(w);
            return new ZipSwap.Result(w.toByteArray(), how);
        } catch (Exception e) {
            String why = name.substring(name.lastIndexOf('/') + 1) + ": " + e.getMessage();
            Meshes.PART.refuse(why);
            return new ZipSwap.Result(null, why);
        }
    }

    private static String render(ClassNode c, MethodNode each) throws Exception {
        FieldInsnNode level = null;
        for (AbstractInsnNode i : each.instructions) if (level == null && i.getOpcode() == GETFIELD && ((FieldInsnNode) i).desc.equals(LEVEL)) level = (FieldInsnNode) i;
        MethodNode quad = null;
        for (MethodNode m : c.methods) if (m.name.equals("processQuad") && m.desc.endsWith(")V") && (m.access & (ACC_BRIDGE | ACC_STATIC | ACC_ABSTRACT)) == 0) quad = m;
        if (level == null || quad == null) throw new Exception("it draws in another way");
        String all = "mchyper$renders";
        c.methods.add(AroundPatch.copy(each, all));
        c.fields.add(new FieldNode(ACC_PRIVATE | ACC_SYNTHETIC | ACC_TRANSIENT, KEPT, H, null, null));
        int turn = each.maxLocals;
        InsnList l = new InsnList();
        LabelNode go = new LabelNode(), skip = new LabelNode();
        l.add(new VarInsnNode(ALOAD, 0));
        l.add(new VarInsnNode(ALOAD, 0));
        l.add(new FieldInsnNode(GETFIELD, c.name, KEPT, H));
        l.add(new MethodInsnNode(INVOKESTATIC, HYPER, "of", "(" + H + ")" + H, false));
        l.add(new FieldInsnNode(PUTFIELD, c.name, KEPT, H));
        l.add(new VarInsnNode(ALOAD, 0));
        l.add(new FieldInsnNode(GETFIELD, c.name, KEPT, H));
        l.add(new VarInsnNode(ALOAD, 0));
        l.add(new FieldInsnNode(GETFIELD, level.owner, level.name, LEVEL));
        for (int k = 1; k <= 3; k++) l.add(new VarInsnNode(ALOAD, k));
        l.add(new MethodInsnNode(INVOKEVIRTUAL, HYPER, "turn", "(" + LEVEL + MODEL + STATE + POS + ")I", false));
        l.add(new VarInsnNode(ISTORE, turn));
        l.add(new VarInsnNode(ILOAD, turn));
        l.add(new JumpInsnNode(IFEQ, go));
        l.add(new VarInsnNode(ILOAD, turn));
        l.add(new InsnNode(ICONST_2));
        l.add(new JumpInsnNode(IF_ICMPNE, skip));
        AroundPatch.args(l, each);
        l.add(new MethodInsnNode(INVOKEVIRTUAL, c.name, all, each.desc, false));
        l.add(new VarInsnNode(ALOAD, 0));
        l.add(new FieldInsnNode(GETFIELD, c.name, KEPT, H));
        l.add(new VarInsnNode(ALOAD, 2));
        l.add(new MethodInsnNode(INVOKEVIRTUAL, HYPER, "checked", "(" + STATE + ")V", false));
        l.add(skip);
        l.add(new FrameNode(F_SAME, 0, null, 0, null));
        l.add(new InsnNode(RETURN));
        AroundPatch.first(each, l, go);
        l = new InsnList();
        l.add(new VarInsnNode(ALOAD, 0));
        l.add(new VarInsnNode(ALOAD, 0));
        l.add(new FieldInsnNode(GETFIELD, c.name, KEPT, H));
        l.add(new MethodInsnNode(INVOKESTATIC, HYPER, "of", "(" + H + ")" + H, false));
        l.add(new InsnNode(DUP_X1));
        l.add(new FieldInsnNode(PUTFIELD, c.name, KEPT, H));
        l.add(new InsnNode(ICONST_1));
        l.add(new FieldInsnNode(PUTFIELD, HYPER, "drew", "Z"));
        quad.instructions.insert(l);
        return "a block between six whole ones is passed over; one in 64 is drawn all the same, to see nothing comes of it";
    }
}
