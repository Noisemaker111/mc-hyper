// Families "entity-tick.long-jump", ".block-search", ".target-search" and ".line-of-sight": what the game's own goals and behaviours do as they choose and run
// (bridge/Goals, src/game/.../HyperPlaces, HyperBlocks, HyperTargets, HyperRay). Each is stock on its own when a mod changed the code it stands in for.
package mchyper.patch;

import java.util.*;
import mchyper.bridge.*;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class GoalPatch extends FamilyPatch implements Opcodes {
    private static final String W = "net/minecraft/world/", E = W + "entity/", G = E + "ai/goal/", TO_BLOCK = G + "MoveToBlockGoal", REMOVE = G + "RemoveBlockGoal",
        ATTACK = G + "target/NearestAttackableTargetGoal", CONDITIONS = E + "ai/targeting/TargetingConditions", LEAP = E + "ai/behavior/LongJumpToRandomPos", RANDOM = "net/minecraft/util/random/", LEVEL = W + "level/Level", SERVER = "net/minecraft/server/level/ServerLevel",
        CACHE = "net/minecraft/server/level/ServerChunkCache", CHUNK = W + "level/chunk/", OBJ = "Ljava/lang/Object;", LIST = "Ljava/util/List;", OPTIONAL = "Ljava/util/Optional;", BLOCK_POS = "Lnet/minecraft/core/BlockPos;",
        STATE = "L" + W + "level/block/state/BlockState;", GETTER = "L" + W + "level/BlockGetter;", SOURCE = "Lnet/minecraft/util/RandomSource;", CHUNK_AT = "(IIL" + CHUNK + "status/ChunkStatus;Z)L" + CHUNK + "ChunkAccess;", RULE = "Ljava/util/function/Predicate;", ASKED = "(Ljava/lang/Class;L" + W + "phys/AABB;" + RULE + ")" + LIST,
        LIVING = E + "LivingEntity", VEC = "L" + W + "phys/Vec3;", HIT = "L" + W + "phys/BlockHitResult;", SHAPE = "L" + W + "phys/shapes/VoxelShape;", SIDE = "Lnet/minecraft/core/Direction;",
        BLOCK_SAYS = "net/neoforged/neoforge/common/extensions/IBlockExtension", STATE_SAYS = "net/neoforged/neoforge/common/extensions/IBlockStateExtension";

    private static final Map<Around.Part, Map<String, String[]>> NEEDS = new LinkedHashMap<Around.Part, Map<String, String[]>>();

    /** The methods of {@code cls} that must be the game's own for a part, each "name descriptor hash" (two hashes with a bar between: NeoForge's build and Mojang's); "!name" must not be there. */
    private static void need(Around.Part p, String cls, String... methods) {
        Map<String, String[]> m = NEEDS.get(p);
        if (m == null) NEEDS.put(p, m = new LinkedHashMap<String, String[]>());
        m.put(cls, methods);
        p.needed = m.size();
    }

    static {
        need(Goals.JUMP, LEAP, "getJumpCandidate (L" + SERVER + ";)" + OPTIONAL + " cd4fb598bb71aefa");
        need(Goals.JUMP, RANDOM + "WeightedRandom", "getTotalWeight (" + LIST + ")I a91b7b3d50b2cdd7", "getRandomItem (" + SOURCE + LIST + ")" + OPTIONAL + " c1a38c21e9300e6d", "getRandomItem (" + SOURCE + LIST + "I)" + OPTIONAL + " cf8f44ced7a4b470", "getWeightedItem (" + LIST + "I)" + OPTIONAL + " 5f79e7c6a435256c");
        need(Goals.JUMP, RANDOM + "WeightedEntry$IntrusiveBase", "getWeight ()L" + RANDOM + "Weight; 0ba2b63072993fec");
        need(Goals.JUMP, RANDOM + "Weight", "asInt ()I 20c517204de321a7");
        need(Goals.BLOCKS, TO_BLOCK, "findNearestBlock ()Z 3dfa12970b7584f0");
        need(Goals.BLOCKS, REMOVE, "isValidTarget (L" + W + "level/LevelReader;" + BLOCK_POS + ")Z 7aafc86d9a4e4da2");
        need(Goals.BLOCKS, E + "Mob", "isWithinRestriction (" + BLOCK_POS + ")Z 74d1e1df1807e0d1", "hasRestriction ()Z 2e19a613f3b4c6f3");
        need(Goals.BLOCKS, CHUNK + "LevelChunk", "getBlockState (" + BLOCK_POS + ")" + STATE + " ef8784e9306dc071");
        need(Goals.BLOCKS, CHUNK + "PalettedContainer", "maybeHas (" + RULE + ")Z 1d9f0358a0ed7771");
        need(Goals.BLOCKS, LEVEL, "getChunk " + CHUNK_AT + " 19928a32715ded94");
        need(Goals.BLOCKS, CACHE, "getChunk " + CHUNK_AT + " 57599c2a1b699b61", "storeInCache (JL" + CHUNK + "ChunkAccess;L" + CHUNK + "status/ChunkStatus;)V 6c9eadad62ab9f38");
        need(Goals.BLOCKS, BLOCK_SAYS, "canEntityDestroy (" + STATE + GETTER + BLOCK_POS + "L" + E + "Entity;)Z 5fa173fe0bd852b8");
        need(Goals.BLOCKS, STATE_SAYS, "canEntityDestroy (" + GETTER + BLOCK_POS + "L" + E + "Entity;)Z ad52c9c690e33aea");
        need(Goals.TARGET, ATTACK, "findTarget ()V a420420969aa7e6f");
        need(Goals.TARGET, CONDITIONS);
        need(Goals.SIGHT, LIVING, "hasLineOfSight (L" + E + "Entity;)Z 55ab74cea2bda30d|44bf6ca775bad530");
        need(Goals.SIGHT, W + "level/BlockGetter", "clip (L" + W + "level/ClipContext;)" + HIT + " 235dc0206581ea25", "traverseBlocks (" + VEC + VEC + OBJ + "Ljava/util/function/BiFunction;Ljava/util/function/Function;)" + OBJ + " a83b3785a26db0e2",
            "clipWithInteractionOverride (" + VEC + VEC + BLOCK_POS + SHAPE + STATE + ")" + HIT + " 611a6b55f33a58bd", "lambda$clip$2 (L" + W + "level/ClipContext;" + BLOCK_POS + ")" + HIT + " 0acb84fe7874d427", "lambda$clip$3 (L" + W + "level/ClipContext;)" + HIT + " 32b2d5e3f2e5d476");
        need(Goals.SIGHT, W + "level/ClipContext", "getBlockShape (" + STATE + GETTER + BLOCK_POS + ")" + SHAPE + " 4c3b1ca257c2f281", "getFluidShape (L" + W + "level/material/FluidState;" + GETTER + BLOCK_POS + ")" + SHAPE + " 9050b62a53635a42");
        need(Goals.SIGHT, LEVEL, "getBlockState (" + BLOCK_POS + ")" + STATE + " 8a57f44605dd820c", "getFluidState (" + BLOCK_POS + ")L" + W + "level/material/FluidState; 6195a498242e9edd", "getChunk (II)L" + CHUNK + "LevelChunk; fbfa499059124845", "!clip", "!clipWithInteractionOverride");
        need(Goals.SIGHT, SERVER, "!clip", "!clipWithInteractionOverride", "!getBlockState");
        need(Goals.SIGHT, CHUNK + "LevelChunk", "getBlockState (" + BLOCK_POS + ")" + STATE + " ef8784e9306dc071");
        need(Goals.SIGHT, W + "phys/shapes/VoxelShape", "clip (" + VEC + VEC + BLOCK_POS + ")" + HIT + " 0ce6296c48769ccb");
        need(Goals.SIGHT, W + "phys/AABB", "clip (Ljava/lang/Iterable;" + VEC + VEC + BLOCK_POS + ")" + HIT + " 1384aad39a09b14f", "getDirection (L" + W + "phys/AABB;" + VEC + "[D" + SIDE + "DDD)" + SIDE + " 8ae5f60ce29013de", "clipPoint ([D" + SIDE + "DDDDDDDD" + SIDE + "DDD)" + SIDE + " 112b4a31b0701633");
    }

    @Override public String id() { return "entity-tick.goals"; }

    @Override public boolean wants(String name, byte[] bytes) {
        for (Map<String, String[]> m : NEEDS.values()) if (m.containsKey(name)) return true;
        return false;
    }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        ClassNode c = Hooks.node(in);
        StringBuilder said = new StringBuilder();
        boolean changed = false;
        for (Map.Entry<Around.Part, Map<String, String[]>> n : NEEDS.entrySet()) {
            String[] pins = n.getValue().get(name);
            if (pins == null) continue;
            Around.Part p = n.getKey();
            if (said.length() > 0) said.append("; ");
            try {
                for (String one : pins) {
                    if (one.charAt(0) == '!') {
                        for (MethodNode m : c.methods) if (m.name.equals(one.substring(1))) throw new Exception("it answers " + m.name + " itself");
                        continue;
                    }
                    String[] m = one.split(" ");
                    String why = Hooks.verified(loader, in, name, m[0], m[1], Arrays.asList(m[2].split("\\|")));
                    if (!why.isEmpty()) throw new Exception(why);
                }
                String how = patch(c, name);
                changed |= !how.isEmpty();
                p.proved(name);
                said.append(p.id()).append(": ").append(how.isEmpty() ? "shape proved unchanged" : how);
            } catch (Exception e) {
                p.refuse(name.substring(name.lastIndexOf('/') + 1) + ": " + e.getMessage());
                said.append(p.id()).append(" stays stock: ").append(e.getMessage());
            }
        }
        if (!changed) return new ZipSwap.Result(in, said.toString());
        ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
        c.accept(w);
        return new ZipSwap.Result(w.toByteArray(), said.toString());
    }

    /** No class here is in two parts that change it. */
    private static String patch(ClassNode c, String name) throws Exception {
        if (name.equals(LEAP)) {
            MindPatch.field(c, "mchyper$places", OBJ);
            answer(c, "getJumpCandidate", "(L" + SERVER + ";)" + OPTIONAL, 2, new MethodInsnNode(INVOKESTATIC, E + "ai/behavior/HyperPlaces", "draw", "(L" + LEAP + ";L" + SERVER + ";)" + OPTIONAL, false));
            AroundPatch.define(c, "HyperPlaces", null);
            return "a place to leap to is drawn from kept sums; shadow-verified at run time";
        }
        if (name.equals(TO_BLOCK)) {
            MindPatch.show(c, "searchRange", "verticalSearchRange");
            answer(c, "findNearestBlock", "()Z", 1, new MethodInsnNode(INVOKESTATIC, G + "HyperBlocks", "search", "(L" + TO_BLOCK + ";)I", false));
            AroundPatch.define(c, "HyperBlocks", null);
            return "only chunks that may hold the block are looked through; shadow-verified at run time";
        }
        if (name.equals(LIVING)) {
            answer(c, "hasLineOfSight", "(L" + E + "Entity;)Z", 2, new MethodInsnNode(INVOKESTATIC, E + "HyperRay", "sees", "(L" + LIVING + ";L" + E + "Entity;)I", false));
            AroundPatch.define(c, "HyperRay", null);
            return "the ray from eye to eye is Blood's; shadow-verified at run time";
        }
        if (name.equals(REMOVE)) { MindPatch.show(c, "blockToRemove"); return "the block made visible"; }
        if (name.equals(CONDITIONS)) { MindPatch.show(c, "selector"); return "the rule made visible"; }
        if (name.equals(ATTACK)) {
            MethodInsnNode ask = null;
            InsnList l = Hooks.method(c, "findTarget", "()V").instructions;
            for (AbstractInsnNode i : l) if (i instanceof MethodInsnNode && ((MethodInsnNode) i).name.equals("getEntitiesOfClass")) {
                if (ask != null || !((MethodInsnNode) i).desc.equals(ASKED) || !((MethodInsnNode) i).owner.equals(LEVEL)) throw new Exception("findTarget searches another way");
                ask = (MethodInsnNode) i;
            }
            if (ask == null) throw new Exception("findTarget does not search");
            l.insertBefore(ask, new VarInsnNode(ALOAD, 0));
            l.set(ask, new MethodInsnNode(INVOKESTATIC, G + "target/HyperTargets", "near", "(L" + LEVEL + ";" + ASKED.substring(1).replace(")" + LIST, "L" + ATTACK + ";)" + LIST), false));
            MindPatch.field(c, "mchyper$rule", OBJ);
            MindPatch.field(c, "mchyper$kinds", OBJ);
            AroundPatch.define(c, "HyperTargets", null);
            return "only what its rule can accept is looked at; shadow-verified at run time";
        }
        return "";
    }

    /** Returns what ours answers, unless that is null (an object) or 0 (a yes or no, given as 2 or 1); {@code spare} is a local the method has not set yet. */
    private static void answer(ClassNode c, String name, String desc, int spare, MethodInsnNode ours) {
        MethodNode m = Hooks.method(c, name, desc);
        InsnList l = new InsnList();
        LabelNode go = new LabelNode();
        boolean object = desc.endsWith(";");
        AroundPatch.args(l, m);
        l.add(ours);
        l.add(new VarInsnNode(object ? ASTORE : ISTORE, spare));
        l.add(new VarInsnNode(object ? ALOAD : ILOAD, spare));
        l.add(new JumpInsnNode(object ? IFNULL : IFEQ, go));
        l.add(new VarInsnNode(object ? ALOAD : ILOAD, spare));
        if (!object) { l.add(new InsnNode(ICONST_1)); l.add(new InsnNode(ISUB)); }
        l.add(new InsnNode(object ? ARETURN : IRETURN));
        AroundPatch.first(m, l, go);
    }
}
