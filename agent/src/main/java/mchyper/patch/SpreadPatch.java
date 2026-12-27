// Family "fluid-random-tick.water-spread": where a block of water flows to is found in Blood (src/game/.../HyperSpread, blood-dropin/spread.blood).
// All the code the search stands in for must be the game's own; what a block is to water is asked of it, block by block.
package mchyper.patch;

import java.util.*;
import mchyper.bridge.Spreads;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class SpreadPatch extends FamilyPatch implements Opcodes {
    private static final String L = "net/minecraft/world/level/", M = L + "material/", FLOWING = M + "FlowingFluid", GET = "L" + L + "BlockGetter;", POS = "Lnet/minecraft/core/BlockPos;", STATE = "L" + L + "block/state/BlockState;", FLUID = "L" + M + "Fluid;", WAY = "Lnet/minecraft/core/Direction;",
        READ = "L" + L + "LevelReader;", PAIR = "Lcom/mojang/datafixers/util/Pair;", SHAPE = "Lnet/minecraft/world/phys/shapes/VoxelShape;", SPREAD = "(L" + L + "Level;" + POS + STATE + ")Ljava/util/Map;";
    /** "name descriptor hash"; a second hash is Mojang's build of what NeoForge built again. */
    private static final Map<String, String> SHAPES = new HashMap<String, String>();
    static {
        SHAPES.put(FLOWING, "getSpread " + SPREAD + " 8f7dfd9a9c6c3df5,c4c5a3272e09f5ad;;getSlopeDistance (" + READ + POS + "I" + WAY + STATE + POS + "Lit/unimi/dsi/fastutil/shorts/Short2ObjectMap;Lit/unimi/dsi/fastutil/shorts/Short2BooleanMap;)I 06ba9d0cd608ffaf,627d33e55223ce28"
            + ";;canPassThrough (" + GET + FLUID + POS + STATE + WAY + POS + STATE + "L" + M + "FluidState;)Z bf3014d8609cdd2d;;canPassThroughWall (" + WAY + GET + POS + STATE + POS + STATE + ")Z 97c906106b671b31,21b09ed55026ba18;;isWaterHole (" + GET + FLUID + POS + STATE + POS + STATE + ")Z f1e8330e38107eea,501fcde7f0f0f9a8"
            + ";;canHoldFluid (" + GET + POS + STATE + FLUID + ")Z b90829dc3398b234,5337ac9e774fdc6d;;isSourceBlockOfThisType (L" + M + "FluidState;)Z cd2b81723efafd80;;lambda$getSpread$4 (L" + L + "Level;" + POS + POS + STATE + "S)Z db6ca2bf1441f452;;lambda$getSpread$3 (L" + L + "Level;" + POS + "S)" + PAIR + " e601771bbe7c0dd1"
            + ";;lambda$getSlopeDistance$2 (" + POS + READ + STATE + "S)Z cbbbbdd0149eef90;;lambda$getSlopeDistance$1 (" + READ + POS + "S)" + PAIR + " 2bfa77250f8da2c2");
        SHAPES.put(M + "WaterFluid", "getSlopeFindDistance (" + READ + ")I 8c94177d34a012ed;;isSame (" + FLUID + ")Z bcf2e37f6ebb6f4c;;getFlowing ()" + FLUID + " 806779d6dc231b82");
        SHAPES.put("net/minecraft/world/phys/shapes/Shapes", "mergedFaceOccludes (" + SHAPE + SHAPE + WAY + ")Z cf409759fe31e434");
        Spreads.PART.needed = SHAPES.size();
    }

    @Override public String id() { return Spreads.PART.id(); }

    @Override public boolean wants(String name, byte[] bytes) { return SHAPES.containsKey(name); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        try {
            for (String one : SHAPES.get(name).split(";;(?=[\\w<])")) {
                String[] p = one.split(" ");
                String why = Hooks.pinned(loader, in, name, p[0], p[1], Arrays.asList(p[2].split(",")));
                if (!why.isEmpty()) throw new Exception(why);
            }
            if (!name.equals(FLOWING)) { Spreads.PART.proved(name); return new ZipSwap.Result(in, "shape proved unchanged"); }
            ClassNode c = new ClassNode();
            new ClassReader(in).accept(c, ClassReader.EXPAND_FRAMES); // what its exit expects is read below
            MethodNode m = Hooks.method(c, "getSpread", SPREAD);
            Set<String> asked = new HashSet<String>(Arrays.asList("canHoldFluid", "canPassThrough"));
            for (MethodNode o : c.methods) if (asked.contains(o.name)) o.access = o.access & ~(ACC_PRIVATE | ACC_PROTECTED) | ACC_PUBLIC | ACC_FINAL;
            for (MethodNode o : c.methods) for (AbstractInsnNode i : o.instructions) // a call to a private method that is one no more
                if (i.getOpcode() == INVOKESPECIAL && ((MethodInsnNode) i).owner.equals(FLOWING) && asked.contains(((MethodInsnNode) i).name)) ((MethodInsnNode) i).setOpcode(INVOKEVIRTUAL);
            // what a sampled answer is compared with is the game's own, without what mods do to it on the way out: they do that to ours
            byte[] jar = Hooks.original(loader, name);
            c.methods.add(AroundPatch.copy(jar == null ? m : Hooks.method(Hooks.node(jar), "getSpread", SPREAD), "mchyper$spread"));
            LabelNode out = null;
            for (AbstractInsnNode i : m.instructions) if (out == null && i.getOpcode() == IFEQ && i.getPrevious() instanceof MethodInsnNode && ((MethodInsnNode) i.getPrevious()).name.equals("hasNext")) out = ((JumpInsnNode) i).label;
            AbstractInsnNode last = out == null ? null : Sym.real(out);
            if (last == null || last.getOpcode() != ALOAD) throw new Exception("its answer is not read after its loop");
            int map = ((VarInsnNode) last).var, own = 4; // this and what it was given
            AbstractInsnNode f = out;
            while (f != null && !(f instanceof FrameNode)) f = f.getNext();
            if (f == null) throw new Exception("its exit has no frame");
            InsnList l = new InsnList();
            LabelNode go = new LabelNode();
            AroundPatch.args(l, m);
            l.add(new MethodInsnNode(INVOKESTATIC, M + "HyperSpread", "spread", "(L" + FLOWING + ";" + SPREAD.substring(1).replace("util/Map;", "util/EnumMap;"), false));
            l.add(new InsnNode(DUP));
            l.add(new JumpInsnNode(IFNULL, go));
            l.add(new VarInsnNode(ASTORE, map));
            int at = 0;
            for (Object is : ((FrameNode) f).local) { // a class Mixin wove keeps more there than the game's file does: nothing past the exit reads it
                if (at >= own && at != map && is != TOP) {
                    if (is == LONG || is == DOUBLE || is == FLOAT || is instanceof LabelNode) throw new Exception("its exit expects a number of another kind");
                    l.add(new InsnNode(is == INTEGER ? ICONST_0 : ACONST_NULL));
                    l.add(new VarInsnNode(is == INTEGER ? ISTORE : ASTORE, at));
                }
                at += is == LONG || is == DOUBLE ? 2 : 1;
            }
            l.add(new JumpInsnNode(GOTO, out)); // out by the game's own way: a mod's hook on the answer still runs
            l.add(go);
            l.add(new FrameNode(F_NEW, own, new Object[] { FLOWING, L + "Level", "net/minecraft/core/BlockPos", L + "block/state/BlockState" }, 1, new Object[] { "java/util/EnumMap" }));
            l.add(new InsnNode(POP));
            m.instructions.insert(l);
            AroundPatch.define(c, "HyperSpread", null);
            Spreads.PART.proved(name);
            ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
            c.accept(w);
            return new ZipSwap.Result(w.toByteArray(), "where water flows to is found in Blood; shadow-verified at run time");
        } catch (Exception e) {
            String why = name.substring(name.lastIndexOf('/') + 1) + ": " + e.getMessage();
            Spreads.PART.refuse(why);
            return new ZipSwap.Result(null, why);
        }
    }
}
