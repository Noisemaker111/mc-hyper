// Five families under the features of new land, both "No Blood": what is left of each is reads of the game's own objects.
// "worldgen-chunks.land-reads": the nine chunks a chunk's features can reach are found once, and blocks read straight from them (src/game/.../HyperLand).
// "worldgen-chunks.ground-layers": "so many on every layer of ground" goes down each column once, not once a layer (src/game/.../HyperLayers).
// "worldgen-chunks.face-spread": of the faces sculk veins and lichen could grow on, the places where nothing may grow are passed over first (src/game/.../HyperFaces).
// "worldgen-chunks.placement-walk": the rules that say where a feature goes are gone through one inside the other, not as streams (src/game/.../HyperPlaced).
// "worldgen-chunks.ore-vein": what holds for a whole layer, chunk or section of a vein is asked once, not of every block (src/game/.../HyperOre).
package mchyper.patch;

import java.util.*;
import mchyper.bridge.*;
import mchyper.map.ShapeHash;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class LandPatch extends FamilyPatch implements Opcodes {
    private static final String N = "net/minecraft/", W = N + "world/level/", C = W + "chunk/", REGION = N + "server/level/WorldGenRegion", RULE = W + "levelgen/placement/CountOnEveryLayerPlacement",
        CONTEXT = W + "levelgen/placement/PlacementContext", ACCESS = "L" + C + "ChunkAccess;", SECTION = "L" + C + "LevelChunkSection;", AT = "(L" + N + "core/BlockPos;)", STATE = "L" + W + "block/state/BlockState;",
        FLUID = "L" + W + "material/FluidState;", TYPE = "L" + W + "levelgen/Heightmap$Types;", STREAM = "Ljava/util/stream/Stream;", WHERE = "(L" + CONTEXT + ";L" + N + "util/RandomSource;L" + N + "core/BlockPos;)" + STREAM,
        B = W + "block/", SPREADER = B + "MultifaceSpreader", LEVEL = "L" + W + "BlockGetter;", POS = "L" + N + "core/BlockPos;", SIDE = "L" + N + "core/Direction;", TO = "L" + SPREADER + "$SpreadPos;",
        SPREAD = "(" + STATE + "L" + W + "LevelAccessor;" + POS + "Z)J", CUBE = "(L" + N + "world/phys/shapes/VoxelShape;)Z", SHAPES_OF = N + "world/phys/shapes/Shapes", BRIDGE = "mchyper/bridge/Lands",
        P = W + "levelgen/placement/", PLACE = P + "PlacedFeature", RANDOM = "L" + N + "util/RandomSource;", WALK = "(L" + CONTEXT + ";" + RANDOM + POS + ")Z", OWN = "mchyper$own$placeWithContext",
        ORE = W + "levelgen/feature/OreFeature", VEIN = "(L" + W + "WorldGenLevel;" + RANDOM + "L" + W + "levelgen/feature/configurations/OreConfiguration;DDDDDDIIIII)Z";
    /** "name descriptor hash": the same code in the game's jar and in NeoForge's. */
    private static final Map<String, String[]> SHAPES = new HashMap<String, String[]>(), FACES = new HashMap<String, String[]>(), PLACES = new HashMap<String, String[]>();
    static {
        SHAPES.put(REGION, new String[] { "getChunk (II)" + ACCESS + " 0bd429d9c2d195cb", "getChunk (IIL" + C + "status/ChunkStatus;Z)" + ACCESS + " 3352a61946b9fe7a", "getBlockState " + AT + STATE + " 30a5bb59b6f4efa0",
            "getFluidState " + AT + FLUID + " 83d213a96398c45e", "getHeight (" + TYPE + "II)I ca6a32828078e317", "getMinBuildHeight ()I b6e821a22482cd10", "ensureCanWrite " + AT + "Z 1bb0a622a375f344" });
        SHAPES.put(C + "ProtoChunk", new String[] { "getBlockState " + AT + STATE + " 8f8cf3daad880341", "getFluidState " + AT + FLUID + " 9efacb7f5b4be123" });
        SHAPES.put(C + "ChunkAccess", new String[] { "getSection (I)" + SECTION + " 115c023a8b66cce3", "getSections ()[" + SECTION + " 8cfd290b02bd4568", "getMinBuildHeight ()I 3bc16c24cf260b34",
            "getHeight ()I 2b93f93aa8cf614e", "getHeight (" + TYPE + "II)I afdf2750396ccff8" });
        SHAPES.put(C + "LevelChunkSection", new String[] { "getBlockState (III)" + STATE + " 891e5c530645886f", "getFluidState (III)" + FLUID + " 14260bd2efd626f2", "hasOnlyAir ()Z 7f8376cc755a2a63" });
        SHAPES.put(N + "server/level/GenerationChunkHolder", new String[] { "getChunkIfPresentUnchecked (L" + C + "status/ChunkStatus;)" + ACCESS + " 06de290b0fd387f8" });
        Lands.READS.needed = SHAPES.size();
        SHAPES.put(CONTEXT, new String[] { "getHeight (" + TYPE + "II)I a3b4cc50cc6ef349", "getBlockState " + AT + STATE + " 27318019b2dfdd36" });
        SHAPES.put(RULE, new String[] { "getPositions " + WHERE + " d2ef7126a0dca399", "findOnGroundYPosition (L" + CONTEXT + ";IIII)I a6f5d8ff9f28e6da", "isEmpty (" + STATE + ")Z 00cfdfd49386a546" });
        Lands.LAYERS.needed = 2;
        String by = STATE + "L" + W + "LevelAccessor;" + POS, near = "(" + LEVEL + POS + POS + SIDE + STATE + ")Z", types = "()[L" + SPREADER + "$SpreadType;", at = "(" + POS + SIDE + SIDE + ")" + TO, all = "Ljava/util/Optional;";
        FACES.put(SPREADER, new String[] { "spreadAll " + SPREAD + " 54da4507fa13a4bc", "spreadFromFaceTowardAllDirections (" + by + SIDE + "Z)J 8528840af7010284", "spreadFromFaceTowardDirection (" + by + SIDE + SIDE + "Z)" + all + " e16cdd73bcb1f532",
            "getSpreadFromFaceTowardDirection (" + STATE + LEVEL + POS + SIDE + SIDE + "L" + SPREADER + "$SpreadPredicate;)" + all + " fa13394a9177a7f9", "lambda$spreadAll$4 (" + by + "Z" + SIDE + ")Ljava/lang/Long; ffc7227ce8ad9598",
            "lambda$spreadAll$3 (" + STATE + SIDE + ")Z 836020a98f0d9741", "lambda$spreadFromFaceTowardAllDirections$6 (" + by + SIDE + "Z" + SIDE + ")" + all + " 530f915ffb85dc82",
            "lambda$spreadFromFaceTowardDirection$7 (L" + W + "LevelAccessor;Z" + TO + ")" + all + " d4d7d8508a7f0331" });
        FACES.put(SPREADER + "$DefaultSpreaderConfig", new String[] { "stateCanBeReplaced " + near + " 0492bb8c9ca8ddba", "canSpreadInto (" + LEVEL + POS + TO + ")Z 92b4f578876338bf" });
        FACES.put(B + "SculkVeinBlock$SculkVeinSpreaderConfig", new String[] { "stateCanBeReplaced " + near + " 4ad7003e2d5871a6" });
        FACES.put(B + "MultifaceBlock", new String[] { "isValidStateForPlacement (" + LEVEL + STATE + POS + SIDE + ")Z af82bda6a83e49e3", "isFaceSupported (" + SIDE + ")Z 718d38a0687a320a" });
        FACES.put(SPREADER + "$SpreadType$1", new String[] { "getSpreadPos " + at + " c67f00568a734529" });
        FACES.put(SPREADER + "$SpreadType$2", new String[] { "getSpreadPos " + at + " 7c20a01478f4510f" });
        FACES.put(SPREADER + "$SpreadType$3", new String[] { "getSpreadPos " + at + " 16e509ef58aa1f78" });
        Lands.FACES.needed = FACES.size();
        SHAPES.putAll(FACES);
        PLACES.put(PLACE, new String[] { "placeWithContext " + WALK + " 2e2c1a38d997a70c", "lambda$placeWithContext$4 (L" + W + "levelgen/feature/ConfiguredFeature;L" + CONTEXT + ";" + RANDOM + "Lorg/apache/commons/lang3/mutable/MutableBoolean;" + POS + ")V cd93f7b7cfde568c",
            "lambda$placeWithContext$3 (L" + P + "PlacementModifier;L" + CONTEXT + ";" + RANDOM + POS + ")" + STREAM + " ff56e5520768dd93" });
        PLACES.put(P + "PlacementFilter", new String[] { "getPositions " + WHERE + " a8d846a8a08825a5" });
        PLACES.put(P + "RepeatingPlacement", new String[] { "getPositions " + WHERE + " bda8bb171bed0524", "lambda$getPositions$0 (" + POS + "I)" + POS + " 4616e2a4358ccf3e" });
        Lands.PLACED.needed = PLACES.size();
        SHAPES.putAll(PLACES);
        SHAPES.put(ORE, new String[] { "doPlace " + VEIN + " 5cb8788087d6f651" });
        SHAPES.put(C + "BulkSectionAccess", new String[] { "getSection (" + POS + ")" + SECTION + " b127c18540d7c9e3", "lambda$getSection$0 (" + POS + "IJ)" + SECTION + " 7266754fc93c7903" });
        Lands.ORES.needed = 2;
        SHAPES.put(B + "Block", new String[] { "isShapeFullBlock " + CUBE + " 3e96a81f26ee7bf7" });
    }

    @Override public String id() { return Lands.READS.id(); }

    @Override public boolean wants(String name, byte[] bytes) { return SHAPES.containsKey(name); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        Around.Part part = name.equals(RULE) || name.equals(CONTEXT) ? Lands.LAYERS : FACES.containsKey(name) ? Lands.FACES : PLACES.containsKey(name) ? Lands.PLACED : name.equals(ORE) || name.equals(C + "BulkSectionAccess") ? Lands.ORES : name.equals(B + "Block") ? null : Lands.READS;
        try {
            for (String one : SHAPES.get(name)) {
                String[] p = one.split(" ");
                if (name.equals(PLACE) && p[0].equals("placeWithContext") && p[2].equals(ShapeHash.ofMethod(in, OWN, p[1]))) continue; // where SidePatch put it
                String why = Hooks.verified(loader, in, name, p[0], p[1], p[2]);
                if (!why.isEmpty()) throw new Exception(why);
            }
            if (part != null && !name.equals(REGION) && !name.equals(RULE) && !name.equals(SPREADER) && !name.equals(PLACE) && !name.equals(ORE)) { part.proved(name); return new ZipSwap.Result(in, "shape proved unchanged"); }
            ClassNode c = Hooks.node(in);
            if (name.equals(RULE)) {
                open(c, "count");
                Hooks.door(c, Hooks.method(c, "findOnGroundYPosition", "(L" + CONTEXT + ";IIII)I"));
                ahead(Hooks.method(c, "getPositions", WHERE), W + "levelgen/placement/HyperLayers", "positions", "(L" + RULE + ";" + WHERE.substring(1), null, "java/util/stream/Stream");
                define(c, "HyperLayers");
            } else if (part == null) {
                InsnList l = new InsnList();
                for (int full = 1; full >= 0; full--) {
                    LabelNode other = new LabelNode();
                    l.add(new VarInsnNode(ALOAD, 0));
                    l.add(new MethodInsnNode(INVOKESTATIC, SHAPES_OF, full == 1 ? "block" : "empty", "()L" + N + "world/phys/shapes/VoxelShape;", false));
                    l.add(new JumpInsnNode(IF_ACMPNE, other));
                    l.add(new InsnNode(ICONST_0 + full));
                    l.add(new InsnNode(IRETURN));
                    l.add(other);
                    l.add(new FrameNode(F_SAME, 0, null, 0, null));
                }
                Hooks.method(c, "isShapeFullBlock", CUBE).instructions.insert(l);
            } else if (name.equals(PLACE)) {
                MethodNode m = Hooks.method(c, OWN, WALK);
                yes(m == null ? Hooks.method(c, "placeWithContext", WALK) : m, P + "HyperPlaced", "(L" + PLACE + ";" + WALK.substring(1), true);
                define(c, "HyperPlaced");
            } else if (name.equals(ORE)) {
                yes(Hooks.method(c, "doPlace", VEIN), W + "levelgen/feature/HyperOre", VEIN, false);
                define(c, "HyperOre");
            } else if (name.equals(SPREADER)) {
                open(c, "config");
                InsnList l = new InsnList();
                LabelNode go = new LabelNode();
                MethodNode m = Hooks.method(c, "spreadAll", SPREAD);
                AroundPatch.args(l, m);
                l.add(new MethodInsnNode(INVOKESTATIC, B + "HyperFaces", "spread", "(L" + SPREADER + ";" + SPREAD.substring(1), false));
                l.add(new InsnNode(DUP2));
                l.add(new InsnNode(LCONST_0));
                l.add(new InsnNode(LCMP));
                l.add(new JumpInsnNode(IFLT, go));
                l.add(new InsnNode(LRETURN));
                l.add(go);
                l.add(new FrameNode(F_SAME1, 0, null, 1, new Object[] { LONG }));
                l.add(new InsnNode(POP2));
                m.instructions.insert(l);
                define(c, "HyperFaces");
            } else {
                open(c, "generatingStep");
                open(c, "center");
                c.fields.add(new FieldNode(ACC_PUBLIC | ACC_SYNTHETIC | ACC_TRANSIENT, "mchyper$land", "Ljava/lang/Object;", null, null));
                String land = N + "server/level/HyperLand", self = "(L" + REGION + ";";
                ahead(Hooks.method(c, "getChunk", "(II)" + ACCESS), land, "chunk", self + "II)" + ACCESS, null, C + "ChunkAccess");
                ahead(Hooks.method(c, "getBlockState", AT + STATE), land, "block", self + AT.substring(1) + STATE, null, W + "block/state/BlockState");
                ahead(Hooks.method(c, "getFluidState", AT + FLUID), land, "block", self + AT.substring(1) + STATE, new MethodInsnNode(INVOKEVIRTUAL, W + "block/state/BlockState", "getFluidState", "()" + FLUID, false), W + "block/state/BlockState");
                define(c, "HyperLand");
            }
            if (part != null) part.proved(name);
            ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
            c.accept(w);
            return new ZipSwap.Result(w.toByteArray(), part == null ? "a whole cube and an empty shape are told apart at sight" : name.equals(PLACE) ? "rules are gone through one inside the other" : name.equals(ORE) ? "what holds for a whole section is asked once" : name.equals(SPREADER) ? "places where nothing may grow are passed over first" : name.equals(RULE) ? "each column is gone down once" : "the chunks in reach are found once; shadow-verified at run time");
        } catch (Exception e) {
            String why = name.substring(name.lastIndexOf('/') + 1) + ": " + e.getMessage();
            if (part != null) part.refuse(why);
            return new ZipSwap.Result(null, why);
        }
    }

    private static void open(ClassNode c, String field) throws Exception {
        for (FieldNode f : c.fields) if (f.name.equals(field)) { f.access = f.access & ~(ACC_PRIVATE | ACC_PROTECTED) | ACC_PUBLIC; return; }
        throw new Exception("it has no " + field);
    }

    /** Asks ours first: unless it is null that is the method's answer (after {@code then}), else the game's own code runs. */
    private static void ahead(MethodNode m, String owner, String name, String desc, AbstractInsnNode then, String kind) {
        InsnList l = new InsnList();
        LabelNode go = new LabelNode();
        AroundPatch.args(l, m);
        l.add(new MethodInsnNode(INVOKESTATIC, owner, name, desc, false));
        l.add(new InsnNode(DUP));
        l.add(new JumpInsnNode(IFNULL, go));
        if (then != null) l.add(then);
        l.add(new InsnNode(ARETURN));
        l.add(go);
        l.add(new FrameNode(F_SAME1, 0, null, 1, new Object[] { kind }));
        l.add(new InsnNode(POP));
        m.instructions.insert(l);
    }

    /** For a yes or no: ours answers -1 when the game's own code is to run. */
    private static void yes(MethodNode m, String owner, String desc, boolean self) {
        InsnList l = new InsnList();
        LabelNode go = new LabelNode();
        AroundPatch.args(l, m);
        if (!self) l.remove(l.getFirst());
        l.add(new MethodInsnNode(INVOKESTATIC, owner, "place", desc.replace(")Z", ")I"), false));
        l.add(new InsnNode(DUP));
        l.add(new JumpInsnNode(IFLT, go));
        l.add(new InsnNode(IRETURN));
        l.add(go);
        l.add(new FrameNode(F_SAME1, 0, null, 1, new Object[] { INTEGER }));
        l.add(new InsnNode(POP));
        m.instructions.insert(l);
    }

    private static void define(ClassNode c, String name) {
        MethodNode init = Hooks.method(c, "<clinit>", "()V");
        if (init == null) {
            init = new MethodNode(ACC_STATIC, "<clinit>", "()V", null, null);
            init.instructions.add(new InsnNode(RETURN));
            c.methods.add(init);
        }
        InsnList l = new InsnList();
        l.add(new MethodInsnNode(INVOKESTATIC, "java/lang/invoke/MethodHandles", "lookup", "()Ljava/lang/invoke/MethodHandles$Lookup;", false));
        l.add(new LdcInsnNode(name));
        l.add(new MethodInsnNode(INVOKESTATIC, BRIDGE, "define", "(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;)V", false));
        init.instructions.insert(l);
    }
}
