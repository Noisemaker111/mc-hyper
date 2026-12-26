// What creatures ask about their surroundings (bridge/Around, src/game/.../HyperAround, HyperShapes, HyperPoi): in a fluid, in fire, a hazard beside a
// path's step, two boxes overlapping, beds and jobs in reach. Seven parts, each stock on its own when a mod changed the code it stands in for.
package mchyper.patch;

import java.util.*;
import mchyper.bridge.Around;
import mchyper.map.ShapeHash;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class AroundPatch extends FamilyPatch implements Opcodes {
    private static final String W = "net/minecraft/world/", ENTITY = W + "entity/Entity", NODES = W + "level/pathfinder/WalkNodeEvaluator", CONTEXT = W + "level/pathfinder/PathfindingContext", TYPE = "L" + W + "level/pathfinder/PathType;",
        SHAPES = W + "phys/shapes/Shapes", POI = W + "entity/ai/village/poi/PoiManager", STORE = W + "level/chunk/storage/SectionStorage", BLOCKS = W + "level/block/Blocks", AROUND = W + "entity/HyperAround", BRIDGE = "mchyper/bridge/Around",
        POS = "Lnet/minecraft/core/BlockPos;", FLUID = "L" + W + "level/material/FluidState;", STREAM = "Ljava/util/stream/Stream;", BOX = "L" + W + "phys/AABB;", TEST = "Ljava/util/function/Predicate;", SPACE = "L" + POI + "$Occupancy;", CHUNK = W + "level/ChunkPos",
        JOIN = "(L" + W + "phys/shapes/VoxelShape;L" + W + "phys/shapes/VoxelShape;L" + W + "phys/shapes/BooleanOp;)", SQUARE = "(" + TEST + POS + "I" + SPACE + ")" + STREAM, BESIDE = "(L" + CONTEXT + ";III" + TYPE + ")" + TYPE, FLOW = "updateFluidHeightAndDoFluidPushing",
        OPTIONAL = "Ljava/util/Optional;", STATE = "L" + W + "level/block/state/BlockState;", VEC = "L" + W + "phys/Vec3;", E = "L" + ENTITY + ";", INTO = "Lnet/minecraft/world/level/Level;" + POS + E, MAP = "it/unimi/dsi/fastutil/longs/Long2ObjectMap";

    private static final class Need {
        final Around.Part part; final String cls, name, desc, hash;
        Need(Around.Part part, String cls, String name, String desc, String hash) { this.part = part; this.cls = cls; this.name = name; this.desc = desc; this.hash = hash; }
    }
    private static final Map<String, List<Need>> NEEDS = new HashMap<String, List<Need>>();

    private static void need(Around.Part part, String cls, String name, String desc, String hash) {
        List<Need> l = NEEDS.get(cls);
        if (l == null) NEEDS.put(cls, l = new ArrayList<Need>());
        boolean first = true;
        for (Need n : l) first &= n.part != part;
        if (first) part.needed++;
        l.add(new Need(part, cls, name, desc, hash));
    }

    static {
        need(Around.FLUID, ENTITY, FLOW, "()V", "9730a584c9b0829c");
        need(Around.FLUID, W + "level/Level", "getFluidState", "(" + POS + ")" + FLUID, "6195a498242e9edd");
        need(Around.FLUID, W + "level/chunk/LevelChunk", "getFluidState", "(III)" + FLUID, "c22d1e37a5c2e1ae");
        need(Around.FLUID, W + "level/chunk/LevelChunkSection", "getFluidState", "(III)" + FLUID, "14260bd2efd626f2");
        need(Around.FIRE, ENTITY, "move", "(L" + W + "entity/MoverType;L" + W + "phys/Vec3;)V", null);
        need(Around.FIRE, W + "level/LevelReader", "getBlockStatesIfLoaded", "(" + BOX + ")" + STREAM, "030dcc7bfd6aec67");
        need(Around.FIRE, W + "level/LevelReader", "hasChunksAt", "(IIIIII)Z", "cdee8f9dd3c41583");
        need(Around.FIRE, W + "level/BlockGetter", "getBlockStates", "(" + BOX + ")" + STREAM, "149f58609b007062");
        need(Around.INSIDE, ENTITY, "checkInsideBlocks", "()V", null);
        need(Around.INSIDE, ENTITY, "onInsideBlock", "(" + STATE + ")V", "8cd2510271575d84");
        need(Around.INSIDE, W + "level/block/state/BlockBehaviour", "entityInside", "(" + STATE + INTO + ")V", "8cd2510271575d84");
        need(Around.INSIDE, W + "level/block/state/BlockBehaviour$BlockStateBase", "entityInside", "(" + INTO + ")V", "65b610979bcf2725");
        need(Around.WALL, ENTITY, "isInWall", "()Z", null);
        need(Around.PATH, NODES, "checkNeighbourBlocks", BESIDE, "79b72d3585e62251");
        need(Around.PATH, NODES, "getPathTypeFromState", "(L" + W + "level/BlockGetter;" + POS + ")" + TYPE, "e691b2280a3a4ec1");
        need(Around.PATH, CONTEXT, "getPathTypeFromState", "(III)" + TYPE, "25a978c5ec44f06d");
        need(Around.PATH, BLOCKS, "rebuildCache", "()V", null);
        need(Around.OVERLAP, SHAPES, "joinIsNotEmpty", JOIN + "Z", "39b1d9477f7588a6");
        need(Around.POI, POI, "getInSquare", SQUARE, "013b1bf872f6d1b2");
        need(Around.POI, POI, "getInChunk", "(" + TEST + "L" + CHUNK + ";" + SPACE + ")" + STREAM, "a88e361cc1dd0fd0");
        need(Around.POI, STORE, "getOrLoad", "(J)" + OPTIONAL, "49b8c2aec227e3b8");
        need(Around.POI, STORE, "get", "(J)" + OPTIONAL, "eb826d34c7673e8a");
        need(Around.POI, CHUNK, "rangeClosed", "(L" + CHUNK + ";I)" + STREAM, "128d1fa0d197724d");
    }

    @Override public String id() { return "entity-tick.surroundings"; }

    @Override public boolean wants(String name, byte[] bytes) { return NEEDS.containsKey(name); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        ClassNode c = Hooks.node(in);
        String simple = name.substring(name.lastIndexOf('/') + 1);
        Set<Around.Part> good = new LinkedHashSet<Around.Part>();
        StringBuilder said = new StringBuilder();
        for (Need n : NEEDS.get(name)) good.add(n.part);
        for (Need n : NEEDS.get(name)) {
            String is = Hooks.method(c, n.name, n.desc) == null ? "missing" : n.hash == null ? null : ShapeHash.ofMethod(in, n.name, n.desc);
            if (is == null || is.equals(n.hash)) continue;
            String why = is.equals("missing") ? is : Hooks.check(loader, in, c, n.name, n.desc);
            if (why.isEmpty() || !good.remove(n.part)) continue;
            n.part.refuse(simple + "." + n.name + " is not the code it was ported from (" + is + "): " + why);
            said.append(n.part.id()).append(" stays stock; ");
        }
        boolean changed = false;
        for (Around.Part p : good) try {
            String how = patch(loader, in, c, name, p);
            p.proved(name);
            changed |= !how.isEmpty();
            said.append(p.id()).append(how.isEmpty() ? ": shape proved unchanged; " : ": " + how + "; ");
        } catch (Exception e) {
            // what was put in so far asks a part that is off, and does as the game does
            p.refuse(simple + ": " + e.getMessage());
            said.append(p.id()).append(" stays stock; ");
        }
        if (name.equals(ENTITY)) { c.fields.add(new FieldNode(ACC_PUBLIC | ACC_SYNTHETIC | ACC_TRANSIENT, "mchyper$look", "Ljava/lang/Object;", null, null)); define(c, "HyperAround$One HyperAround$Look HyperAround$1 HyperAround$2 HyperAround$3 HyperAround$4 HyperAround", AROUND); changed = true; }
        if (!changed) return new ZipSwap.Result(in, said.toString());
        ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
        c.accept(w);
        return new ZipSwap.Result(w.toByteArray(), said.toString());
    }

    private static String patch(ClassLoader loader, byte[] in, ClassNode c, String name, Around.Part p) throws Exception {
        if (p == Around.FLUID && name.equals(ENTITY)) {
            MethodNode m = Hooks.method(c, FLOW, "()V");
            InsnList l = new InsnList();
            LabelNode go = new LabelNode();
            l.add(new VarInsnNode(ALOAD, 0));
            l.add(new MethodInsnNode(INVOKESTATIC, AROUND, "dry", "(L" + ENTITY + ";)Z", false));
            l.add(new JumpInsnNode(IFEQ, go));
            l.add(new InsnNode(RETURN));
            first(m, l, go);
            int floors = 0;
            for (MethodNode f : c.methods) if (f.desc.equals("(" + VEC + ")" + VEC) && FLOORS.contains(String.valueOf(ShapeHash.ofMethod(in, f.name, f.desc)))) {
                l = new InsnList();
                go = new LabelNode();
                l.add(new VarInsnNode(ALOAD, 0));
                l.add(new VarInsnNode(ALOAD, 1));
                l.add(new MethodInsnNode(INVOKESTATIC, AROUND, "noFloor", "(" + E + VEC + ")Z", false));
                l.add(new JumpInsnNode(IFEQ, go));
                l.add(new VarInsnNode(ALOAD, 1));
                l.add(new InsnNode(ARETURN));
                first(f, l, go);
                floors++;
            }
            return "a body with no fluid near is done in one look" + (floors > 0 ? ", " + floors + " mod's search for a fluid to stand on with it" : "");
        }
        if (p == Around.FIRE && name.equals(ENTITY)) {
            int n = 0;
            for (MethodNode m : c.methods) if (m.name.equals("move")) for (AbstractInsnNode i : m.instructions.toArray()) {
                if (!(i instanceof MethodInsnNode) || !((MethodInsnNode) i).name.equals("getBlockStatesIfLoaded")) continue;
                AbstractInsnNode test = Sym.real(i.getNext()), none = test == null ? null : Sym.real(test.getNext());
                if (!(test instanceof InvokeDynamicInsnNode) || !((InvokeDynamicInsnNode) test).desc.equals("()" + TEST) || !(none instanceof MethodInsnNode) || !((MethodInsnNode) none).name.equals("noneMatch")) throw new Exception("move asks for the blocks around it another way");
                proved(in, c, (InvokeDynamicInsnNode) test, "(" + STATE + ")Z", "9efd79fbe560c793");
                m.instructions.remove(i);
                m.instructions.insertBefore(none, new VarInsnNode(ALOAD, 0));
                m.instructions.set(none, new MethodInsnNode(INVOKESTATIC, AROUND, "noneMatch", "(L" + W + "level/Level;" + BOX + TEST + E + ")Z", false));
                n++;
            }
            if (n != 1) throw new Exception("move asks for the blocks around it " + n + " times");
            return "the fire and lava test runs only where a block acts";
        }
        if (p == Around.INSIDE && name.equals(ENTITY)) {
            byte[] jar = Hooks.original(loader, name);
            if (jar == null) throw new Exception("the game's own copy is not given out");
            String why = Hooks.check(in, c, Hooks.node(jar), "checkInsideBlocks", "()V", false);
            if (!why.isEmpty()) throw new Exception(why);
            MethodNode m = Hooks.method(c, "checkInsideBlocks", "()V");
            int n = 0;
            for (AbstractInsnNode i : m.instructions.toArray()) {
                if (!(i instanceof MethodInsnNode) || !((MethodInsnNode) i).name.equals("hasChunksAt")) continue;
                AbstractInsnNode b = i.getPrevious(), a = b.getPrevious(), no = Sym.real(i.getNext());
                if (a.getOpcode() != ALOAD || b.getOpcode() != ALOAD || no == null || no.getOpcode() != IFEQ) throw new Exception("checkInsideBlocks asks for its chunks another way");
                InsnList l = new InsnList();
                l.add(new VarInsnNode(ALOAD, 0));
                l.add(new VarInsnNode(ALOAD, ((VarInsnNode) a).var));
                l.add(new VarInsnNode(ALOAD, ((VarInsnNode) b).var));
                l.add(new MethodInsnNode(INVOKESTATIC, AROUND, "inert", "(" + E + POS + POS + ")Z", false));
                l.add(new JumpInsnNode(IFNE, ((JumpInsnNode) no).label));
                m.instructions.insert(no, l);
                n++;
            }
            if (n != 1) throw new Exception("checkInsideBlocks asks for its chunks " + n + " times");
            return "a body in blocks that do nothing to it is done in one look";
        }
        if (p == Around.WALL && name.equals(ENTITY)) {
            int n = 0;
            for (AbstractInsnNode i : Hooks.method(c, "isInWall", "()Z").instructions.toArray()) {
                if (!(i instanceof MethodInsnNode) || !((MethodInsnNode) i).name.equals("betweenClosedStream")) continue;
                AbstractInsnNode any = i;
                InvokeDynamicInsnNode test = null;
                while ((any = any.getNext()) != null && !(any instanceof MethodInsnNode)) if (any instanceof InvokeDynamicInsnNode) test = (InvokeDynamicInsnNode) any;
                if (test == null || any == null || !((MethodInsnNode) any).name.equals("anyMatch") || !((MethodInsnNode) i).desc.equals("(" + BOX + ")" + STREAM)) throw new Exception("isInWall asks for the blocks another way");
                proved(in, c, test, "(" + BOX + POS + ")Z", "3b59379d43707708");
                InsnList own = Hooks.method(c, "isInWall", "()Z").instructions;
                own.remove(i);
                own.insertBefore(any, new VarInsnNode(ALOAD, 0));
                own.set(any, new MethodInsnNode(INVOKESTATIC, AROUND, "anyMatch", "(" + BOX + TEST + E + ")Z", false));
                n++;
            }
            if (n != 1) throw new Exception("isInWall asks for the blocks " + n + " times");
            return "a head in air is done in one look";
        }
        if (p == Around.PATH && name.equals(NODES)) {
            MethodNode m = Hooks.method(c, "checkNeighbourBlocks", BESIDE);
            c.methods.add(copy(m, "mchyper$neighbours"));
            open(Hooks.method(c, "getPathTypeFromState", "(L" + W + "level/BlockGetter;" + POS + ")" + TYPE));
            InsnList l = new InsnList();
            LabelNode go = new LabelNode();
            args(l, m);
            l.add(new MethodInsnNode(INVOKESTATIC, AROUND, "harmless", BESIDE.replace(")" + TYPE, ")Z"), false));
            l.add(new JumpInsnNode(IFEQ, go));
            l.add(new VarInsnNode(ALOAD, 4));
            l.add(new InsnNode(ARETURN));
            first(m, l, go);
            return "a step with no hazard beside it is done in one look";
        }
        if (p == Around.PATH && name.equals(BLOCKS)) {
            MethodNode m = Hooks.method(c, "rebuildCache", "()V");
            for (AbstractInsnNode i : m.instructions.toArray()) if (i.getOpcode() == RETURN) m.instructions.insertBefore(i, new MethodInsnNode(INVOKESTATIC, BRIDGE, "tagsChanged", "()V", false));
            return "changed tags are reported";
        }
        if (p == Around.OVERLAP) {
            MethodNode m = Hooks.method(c, "joinIsNotEmpty", JOIN + "Z");
            c.methods.add(copy(m, "mchyper$join"));
            InsnList l = new InsnList();
            LabelNode go = new LabelNode();
            args(l, m);
            l.add(new MethodInsnNode(INVOKESTATIC, W + "phys/shapes/HyperShapes", "overlap", JOIN + "I", false));
            l.add(new InsnNode(DUP));
            l.add(new JumpInsnNode(IFLT, go));
            l.add(new InsnNode(IRETURN));
            l.add(go);
            l.add(new FrameNode(F_FULL, 3, locals(JOIN + "Z"), 1, new Object[] { INTEGER }));
            l.add(new InsnNode(POP));
            m.instructions.insert(l);
            define(c, "HyperShapes", null);
            return "two plain boxes are compared as boxes";
        }
        if (p == Around.POI && name.equals(POI)) {
            MethodNode m = Hooks.method(c, "getInSquare", SQUARE);
            c.methods.add(copy(m, "mchyper$inSquare"));
            InsnList l = new InsnList();
            LabelNode go = new LabelNode();
            l.add(new FieldInsnNode(GETSTATIC, BRIDGE, "POI", "L" + BRIDGE + "$Part;"));
            l.add(new MethodInsnNode(INVOKEVIRTUAL, BRIDGE + "$Part", "on", "()Z", false));
            l.add(new JumpInsnNode(IFEQ, go));
            args(l, m);
            l.add(new MethodInsnNode(INVOKESTATIC, W + "entity/ai/village/poi/HyperPoi", "inSquare", "(L" + POI + ";" + SQUARE.substring(1), false));
            l.add(new InsnNode(ARETURN));
            first(m, l, go);
            define(c, "HyperPoi", null);
            return "only chunk columns that hold a point are searched";
        }
        if (p == Around.POI && name.equals(STORE)) return store(c);
        return "";
    }

    /** Every section the storage stores or lets go of is told to its rows. */
    private static String store(ClassNode c) throws Exception {
        for (FieldNode f : c.fields) if (f.name.equals("levelHeightAccessor")) f.access = f.access & ~(ACC_PRIVATE | ACC_PROTECTED) | ACC_PUBLIC;
        String rows = "mchyper$rows", self = "L" + STORE + ";", obj = "Ljava/lang/Object;", bridge = "mchyper/bridge/Rows";
        c.fields.add(new FieldNode(ACC_PUBLIC | ACC_SYNTHETIC | ACC_TRANSIENT, rows, obj, null, null));
        int puts = 0, removes = 0;
        for (MethodNode m : c.methods) for (AbstractInsnNode i : m.instructions.toArray()) {
            if (i.getOpcode() == PUTFIELD && ((FieldInsnNode) i).name.equals("storage") && !m.name.equals("<init>")) throw new Exception("its map is replaced");
            if (!(i instanceof MethodInsnNode) || !((MethodInsnNode) i).owner.equals(MAP)) continue;
            MethodInsnNode call = (MethodInsnNode) i;
            if (call.name.equals("get") || call.name.equals("defaultReturnValue") || call.name.equals("isEmpty")) continue;
            boolean put = call.name.equals("put") && call.desc.equals("(J" + obj + ")" + obj);
            if (!put && !(call.name.equals("remove") && call.desc.equals("(J)" + obj)) || (m.access & ACC_STATIC) != 0) throw new Exception(m.name + " changes its map with " + call.name);
            m.instructions.insertBefore(i, new VarInsnNode(ALOAD, 0));
            m.instructions.set(i, new MethodInsnNode(INVOKESTATIC, STORE, put ? "mchyper$put" : "mchyper$remove", (put ? "(L" + MAP + ";J" + obj : "(L" + MAP + ";J") + self + ")" + obj, false));
            if (put) puts++; else removes++;
        }
        if (puts == 0 || removes == 0) throw new Exception("its map is changed elsewhere");
        for (int k = 0; k < 2; k++) {
            boolean put = k == 0;
            MethodNode m = new MethodNode(ACC_PRIVATE | ACC_STATIC | ACC_SYNTHETIC, put ? "mchyper$put" : "mchyper$remove", (put ? "(L" + MAP + ";J" + obj : "(L" + MAP + ";J") + self + ")" + obj, null, null);
            int s = put ? 4 : 3;
            m.visitVarInsn(ALOAD, s);
            m.visitInsn(DUP);
            m.visitFieldInsn(GETFIELD, STORE, rows, obj);
            m.visitVarInsn(LLOAD, 1);
            if (put) m.visitVarInsn(ALOAD, 3);
            m.visitMethodInsn(INVOKESTATIC, bridge, put ? "stored" : "removed", put ? "(" + obj + "J" + obj + ")" + obj : "(" + obj + "J)" + obj, false);
            m.visitFieldInsn(PUTFIELD, STORE, rows, obj);
            m.visitVarInsn(ALOAD, 0);
            m.visitVarInsn(LLOAD, 1);
            if (put) m.visitVarInsn(ALOAD, 3);
            m.visitMethodInsn(INVOKEINTERFACE, MAP, put ? "put" : "remove", put ? "(J" + obj + ")" + obj : "(J)" + obj, true);
            m.visitInsn(ARETURN);
            c.methods.add(m);
        }
        return puts + " stores and " + removes + " removals of a section reported";
    }

    // ---- small pieces ----

    /** Mods' code of the form "the step I was given, unless there is a fluid to stand on", by shape: it asks for the fluids of the 2 x 2 x 2 blocks at the feet and does nothing where there are none. Lionfish API 3.1. */
    private static final Set<String> FLOORS = new HashSet<String>(Arrays.asList("523492617ebbbd2a"));

    /** Throws unless the lambda is the class's own method of this shape. */
    private static void proved(byte[] in, ClassNode c, InvokeDynamicInsnNode test, String desc, String hash) throws Exception {
        for (Object o : test.bsmArgs) if (o instanceof Handle && ((Handle) o).getOwner().equals(c.name) && ((Handle) o).getDesc().equals(desc) && hash.equals(ShapeHash.ofMethod(in, ((Handle) o).getName(), desc))) return;
        throw new Exception("the test of the blocks is not the code it was ported from");
    }

    private static void open(MethodNode m) { m.access = m.access & ~(ACC_PRIVATE | ACC_PROTECTED) | ACC_PUBLIC; }

    static MethodNode copy(MethodNode m, String name) {
        MethodNode own = new MethodNode(ACC_PUBLIC | (m.access & ACC_STATIC) | ACC_SYNTHETIC, name, m.desc, null, null);
        m.accept(own);
        return own;
    }

    static void args(InsnList l, MethodNode m) {
        int at = 0;
        if ((m.access & ACC_STATIC) == 0) l.add(new VarInsnNode(ALOAD, at++));
        for (Type t : Type.getArgumentTypes(m.desc)) { l.add(new VarInsnNode(t.getOpcode(ILOAD), at)); at += t.getSize(); }
    }

    private static Object[] locals(String desc) {
        Type[] t = Type.getArgumentTypes(desc);
        Object[] o = new Object[t.length];
        for (int i = 0; i < o.length; i++) o[i] = t[i].getInternalName();
        return o;
    }

    /** Puts code before a method's own, which starts at `go` with nothing on the stack. */
    static void first(MethodNode m, InsnList l, LabelNode go) {
        l.add(go);
        AbstractInsnNode next = m.instructions.getFirst();
        while (next != null && next.getOpcode() < 0 && !(next instanceof FrameNode)) next = next.getNext();
        if (!(next instanceof FrameNode)) l.add(new FrameNode(F_SAME, 0, null, 0, null));
        m.instructions.insert(l);
    }

    /** Defines the classes beside this one as it is initialised, then runs the last one's start, if it has one. */
    static void define(ClassNode c, String names, String start) {
        MethodNode init = Hooks.method(c, "<clinit>", "()V");
        if (init == null) {
            init = new MethodNode(ACC_STATIC, "<clinit>", "()V", null, null);
            init.instructions.add(new InsnNode(RETURN));
            c.methods.add(init);
        }
        InsnList l = new InsnList();
        l.add(new MethodInsnNode(INVOKESTATIC, "java/lang/invoke/MethodHandles", "lookup", "()Ljava/lang/invoke/MethodHandles$Lookup;", false));
        l.add(new LdcInsnNode(names));
        l.add(new MethodInsnNode(INVOKESTATIC, BRIDGE, "define", "(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;)V", false));
        if (start != null) l.add(new MethodInsnNode(INVOKESTATIC, start, "start", "()V", false));
        init.instructions.insert(l);
    }
}
