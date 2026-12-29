// Family "fluid-random-tick.water-spread": what a ticked block of water does (src/game/.../HyperSpread, blood-dropin/spread.blood): whether it lies still, what it
// becomes and where it flows to, each on by itself.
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
    /** The code that says what water becomes ({@link Spreads#NEXT}), and what more there is to a tick that does nothing ({@link Spreads#STILL}). */
    private static final Map<String, String> NEXT = new HashMap<String, String>(), STILL = new HashMap<String, String>();
    private static final String HOOKS = "net/neoforged/neoforge/event/EventHooks", LEVEL = "L" + L + "Level;", KIND = "L" + M + "FluidState;", NEW = "(" + LEVEL + POS + STATE + ")" + KIND, RUN = "(" + LEVEL + POS + KIND + ")V",
        TO = "(" + GET + POS + STATE + WAY + POS + STATE + KIND + FLUID + ")Z";
    static {
        NEXT.put(FLOWING, "getNewLiquid " + NEW + " 2aa9176a02ac1f4e;;canConvertToSource (" + KIND + LEVEL + POS + ")Z 67faf3e503f6c0ac;;getFlowing (IZ)" + KIND + " fab4b184d5c7f1cd;;getSource (Z)" + KIND + " 2f33db5a64733c68");
        NEXT.put(M + "WaterFluid", "canConvertToSource (" + LEVEL + ")Z 3ec729d09c148df6;;getDropOff (" + READ + ")I 718d38a0687a320a");
        NEXT.put(HOOKS, "canCreateFluidSource (" + LEVEL + POS + STATE + ")Z 5d35d8bec96f9dff");
        STILL.put(FLOWING, "spread " + RUN + " ab449977b95c769a;;spreadToSides " + RUN.replace(")", STATE + ")") + " bde81e6afc50cd7d;;canSpreadTo " + TO + " f1053e11b4c1a954");
        STILL.put(M + "WaterFluid", "canBeReplacedWith (" + KIND + GET + POS + FLUID + WAY + ")Z c3c09593269171ab");
        Spreads.NEXT.needed = NEXT.size();
        Spreads.STILL.needed = STILL.size();
        SHAPES.put(FLOWING, "getSpread " + SPREAD + " 8f7dfd9a9c6c3df5,c4c5a3272e09f5ad;;getSlopeDistance (" + READ + POS + "I" + WAY + STATE + POS + "Lit/unimi/dsi/fastutil/shorts/Short2ObjectMap;Lit/unimi/dsi/fastutil/shorts/Short2BooleanMap;)I 06ba9d0cd608ffaf,627d33e55223ce28"
            + ";;canPassThrough (" + GET + FLUID + POS + STATE + WAY + POS + STATE + "L" + M + "FluidState;)Z bf3014d8609cdd2d;;canPassThroughWall (" + WAY + GET + POS + STATE + POS + STATE + ")Z 97c906106b671b31,21b09ed55026ba18;;isWaterHole (" + GET + FLUID + POS + STATE + POS + STATE + ")Z f1e8330e38107eea,501fcde7f0f0f9a8"
            + ";;canHoldFluid (" + GET + POS + STATE + FLUID + ")Z b90829dc3398b234,5337ac9e774fdc6d;;isSourceBlockOfThisType (L" + M + "FluidState;)Z cd2b81723efafd80;;lambda$getSpread$4 (L" + L + "Level;" + POS + POS + STATE + "S)Z db6ca2bf1441f452;;lambda$getSpread$3 (L" + L + "Level;" + POS + "S)" + PAIR + " e601771bbe7c0dd1"
            + ";;lambda$getSlopeDistance$2 (" + POS + READ + STATE + "S)Z cbbbbdd0149eef90;;lambda$getSlopeDistance$1 (" + READ + POS + "S)" + PAIR + " 2bfa77250f8da2c2");
        SHAPES.put(M + "WaterFluid", "getSlopeFindDistance (" + READ + ")I 8c94177d34a012ed;;isSame (" + FLUID + ")Z bcf2e37f6ebb6f4c;;getFlowing ()" + FLUID + " 806779d6dc231b82");
        SHAPES.put("net/minecraft/world/phys/shapes/Shapes", "mergedFaceOccludes (" + SHAPE + SHAPE + WAY + ")Z cf409759fe31e434");
        Spreads.PART.needed = SHAPES.size();
    }

    @Override public String id() { return Spreads.PART.id(); }

    @Override public boolean wants(String name, byte[] bytes) { return SHAPES.containsKey(name) || NEXT.containsKey(name); }

    /** Whether all of a class a part leans on is the game's; the part stays stock otherwise. */
    private static boolean own(mchyper.bridge.Around.Part part, Map<String, String> of, ClassLoader loader, String name, byte[] in) {
        String why = of.containsKey(name) ? other(of.get(name), loader, name, in) : "";
        if (!why.isEmpty()) part.refuse(name.substring(name.lastIndexOf('/') + 1) + ": " + why);
        else if (of.containsKey(name)) part.proved(name);
        return why.isEmpty();
    }

    private static String other(String pins, ClassLoader loader, String name, byte[] in) {
        for (String one : pins.split(";;(?=[\\w<])")) {
            String[] p = one.split(" ");
            String why = Hooks.verified(loader, in, name, p[0], p[1], Arrays.asList(p[2].split(",")));
            if (!why.isEmpty()) return why;
        }
        return "";
    }

    /** Puts a question to HyperSpread before a method's own code: with an answer, that is all it does. */
    private static void ask(MethodNode m, String name, String answers) {
        InsnList l = new InsnList();
        LabelNode go = new LabelNode();
        boolean nothing = answers.equals("Z");
        AroundPatch.args(l, m);
        l.add(new MethodInsnNode(INVOKESTATIC, M + "HyperSpread", name, "(L" + FLOWING + ";" + m.desc.substring(1, m.desc.indexOf(')') + 1) + answers, false));
        if (!nothing) l.add(new InsnNode(DUP));
        l.add(new JumpInsnNode(nothing ? IFEQ : IFNULL, go));
        l.add(new InsnNode(nothing ? RETURN : ARETURN));
        l.add(go);
        Type[] t = Type.getArgumentTypes(m.desc);
        Object[] has = new Object[t.length + 1];
        has[0] = FLOWING;
        for (int i = 0; i < t.length; i++) has[i + 1] = t[i].getInternalName();
        l.add(new FrameNode(F_NEW, has.length, has, nothing ? 0 : 1, nothing ? new Object[0] : new Object[] { M + "FluidState" }));
        l.add(new InsnNode(nothing ? NOP : POP));
        m.instructions.insert(l);
    }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        boolean next = own(Spreads.NEXT, NEXT, loader, name, in), still = own(Spreads.STILL, STILL, loader, name, in);
        if (!SHAPES.containsKey(name)) return new ZipSwap.Result(next ? in : null, next ? "shape proved unchanged" : "not the code this was written from");
        try {
            String other = other(SHAPES.get(name), loader, name, in);
            if (!other.isEmpty()) throw new Exception(other);
            if (!name.equals(FLOWING)) { Spreads.PART.proved(name); return new ZipSwap.Result(in, "shape proved unchanged"); }
            ClassNode c = new ClassNode();
            new ClassReader(in).accept(c, ClassReader.EXPAND_FRAMES); // what its exit expects is read below
            MethodNode m = Hooks.method(c, "getSpread", SPREAD);
            for (MethodNode o : new ArrayList<MethodNode>(c.methods)) if (o.name.equals("canHoldFluid") || o.name.equals("canPassThrough") || o.name.equals("canSpreadTo")) Hooks.door(c, o);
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
            MethodNode becomes = Hooks.method(c, "getNewLiquid", NEW);
            if (next) {
                c.methods.add(AroundPatch.copy(becomes, "mchyper$next"));
                ask(becomes, "next", KIND);
                if (still) ask(Hooks.method(c, "spread", RUN), "still", "Z");
            }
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
            return new ZipSwap.Result(w.toByteArray(), "what water does is found by the drop-in; shadow-verified at run time");
        } catch (Exception e) {
            String why = name.substring(name.lastIndexOf('/') + 1) + ": " + e.getMessage();
            Spreads.PART.refuse(why);
            return new ZipSwap.Result(null, why);
        }
    }
}
