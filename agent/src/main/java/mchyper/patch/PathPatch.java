// Family "entity-tick.path-search": a walking creature's whole search for a way is one Blood call (src/game/.../HyperPath, blood-dropin/path.blood).
// All the code the kernel stands in for must be the game's own; what a block is to a path is proved by patch/AroundPatch.
package mchyper.patch;

import java.util.*;
import mchyper.bridge.Around;
import mchyper.map.ShapeHash;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class PathPatch extends FamilyPatch implements Opcodes {
    private static final String L = "net/minecraft/world/level/", P = L + "pathfinder/", FINDER = P + "PathFinder", WALK = P + "WalkNodeEvaluator", N = "L" + P + "Node;", T = "L" + P + "PathType;", C = "L" + P + "PathfindingContext;", MOB = "Lnet/minecraft/world/entity/Mob;",
        POS = "Lnet/minecraft/core/BlockPos;", MUTABLE = "Lnet/minecraft/core/BlockPos$MutableBlockPos;", WAY = "Lnet/minecraft/core/Direction;", BOX = "Lnet/minecraft/world/phys/AABB;", ENTITY = "Lnet/minecraft/world/entity/Entity;",
        FIND = "(Lnet/minecraft/util/profiling/ProfilerFiller;" + N + "Ljava/util/Map;FIF)L" + P + "Path;", BUILD = "(" + N + POS + "Z)L" + P + "Path;";

    private static final Map<String, String> SHAPES = new HashMap<String, String>();
    static {
        SHAPES.put(FINDER, "findPath " + FIND + " b2d0a89c39e41a65;;getBestH (" + N + "Ljava/util/Set;)F c56de667dbb719d4;;distance (" + N + N + ")F 4c1358234948b84a;;reconstructPath " + BUILD + " 951b37a259ec2b78");
        SHAPES.put(WALK, "getNeighbors ([" + N + N + ")I 673a82e400af4b06;;isNeighborValid (" + N + N + ")Z 66b191b4621b889d;;isDiagonalValid (" + N + N + N + ")Z 351bc6a76a3e61aa;;isDiagonalValid (" + N + ")Z c18235b036b3ea00;;doesBlockHavePartialCollision (" + T + ")Z b5125edea95fa0c1"
            + ";;canReachWithoutCollision (" + N + ")Z 27e26b1352f2cdb5;;getFloorLevel (" + POS + ")D a218c12fef4a2a5b;;getFloorLevel (L" + L + "BlockGetter;" + POS + ")D 5af8338c78a72c3a;;getMobJumpHeight ()D c93dc4095a18ecf1;;getNodeAndUpdateCostToMax (III" + T + "F)" + N + " 8ce4f9b55dc5fe75"
            + ";;getBlockedNode (III)" + N + " 7bf7aea9cc4298ff;;getClosedNode (III" + T + ")" + N + " 7dbe246a7b418f1c;;findAcceptedNode (IIIID" + WAY + T + ")" + N + " 4ab63b9748a4eac0;;tryJumpOn (IIIID" + WAY + T + MUTABLE + ")" + N + " a638120ee4e3d538;;tryFindFirstNonWaterBelow (III" + N + ")" + N + " 70885c4fc8de852e"
            + ";;tryFindFirstGroundNodeBelow (III)" + N + " 281211b002609b84;;hasCollisions (" + BOX + ")Z b74f1c3f7501ea91;;getCachedPathType (III)" + T + " c9b3fe45acc04359;;getPathTypeOfMob (" + C + "III" + MOB + ")" + T + " 3ca01970a2062be5;;getPathTypeWithinMobBB (" + C + "III)Ljava/util/Set; 7abc8f60acecfbe2"
            + ";;getPathType (" + C + "III)" + T + " 29a770f95b69a1ff;;getPathTypeStatic (" + C + MUTABLE + ")" + T + " e426bdb2e56f8f7a");
        SHAPES.put(WALK + "$1", "<clinit> ()V fca5b98cdb9001ce");
        SHAPES.put(P + "NodeEvaluator", "getNode (III)" + N + " d89f9a502049f52f;;prepare (L" + L + "PathNavigationRegion;" + MOB + ")V d07800656bd2d6de");
        SHAPES.put(P + "Node", "distanceTo (" + N + ")F 3b8f06c26d6b7df7;;distanceManhattan (" + N + ")F fa0b2eb479cd0485;;createHash (III)I 96ea6081459e194a");
        SHAPES.put(P + "Target", "updateBest (F" + N + ")V 379a97877fe8fc86");
        SHAPES.put(P + "BinaryHeap", "insert (" + N + ")" + N + " 0ff7e6e7eceb0be8;;pop ()" + N + " ee6ad293bfd132b4;;changeCost (" + N + "F)V 1326c37231068284;;upHeap (I)V d1d31cd71d29eda4;;downHeap (I)V 893e2594d2e2b8cb");
        SHAPES.put(L + "PathNavigationRegion", "getChunk (II)L" + L + "chunk/ChunkAccess; 10489477ea8d5aab;;getEntityCollisions (" + ENTITY + BOX + ")Ljava/util/List; 62b466f4053af0bd;;getBlockState (" + POS + ")L" + L + "block/state/BlockState; 6bc75c821e7dcf24");
        SHAPES.put(L + "CollisionGetter", "noCollision (" + ENTITY + BOX + ")Z c35482d4238861bf");
        Around.SEARCH.needed = SHAPES.size();
    }

    @Override public String id() { return Around.SEARCH.id(); }

    @Override public boolean wants(String name, byte[] bytes) { return SHAPES.containsKey(name); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        try {
            for (String one : SHAPES.get(name).split(";;")) {
                String[] p = one.split(" ");
                String is = ShapeHash.ofMethod(in, p[0], p[1]);
                if (!p[2].equals(is)) throw new Exception(p[0] + " is not the code the search was ported from (" + is + ")");
            }
            if (!name.equals(FINDER)) { Around.SEARCH.proved(name); return new ZipSwap.Result(in, "shape proved unchanged"); }
            ClassNode c = Hooks.node(in);
            for (FieldNode f : c.fields) if (f.name.equals("maxVisitedNodes") || f.name.equals("nodeEvaluator")) f.access = f.access & ~(ACC_PRIVATE | ACC_PROTECTED) | ACC_PUBLIC;
            MethodNode build = Hooks.method(c, "reconstructPath", BUILD), m = Hooks.method(c, "findPath", FIND);
            build.access = build.access & ~(ACC_PRIVATE | ACC_PROTECTED) | ACC_PUBLIC | ACC_FINAL;
            for (MethodNode o : c.methods) for (AbstractInsnNode i : o.instructions) // a call to a private method that is one no more
                if (i.getOpcode() == INVOKESPECIAL && ((MethodInsnNode) i).name.equals("reconstructPath")) ((MethodInsnNode) i).setOpcode(INVOKEVIRTUAL);
            c.methods.add(AroundPatch.copy(m, "mchyper$path"));
            InsnList l = new InsnList();
            LabelNode go = new LabelNode();
            AroundPatch.args(l, m);
            l.add(new MethodInsnNode(INVOKESTATIC, P + "HyperPath", "find", "(L" + FINDER + ";" + FIND.substring(1), false));
            l.add(new InsnNode(DUP));
            l.add(new JumpInsnNode(IFNULL, go));
            l.add(new InsnNode(ARETURN));
            l.add(go);
            l.add(new FrameNode(F_FULL, 7, new Object[] { FINDER, "net/minecraft/util/profiling/ProfilerFiller", P + "Node", "java/util/Map", FLOAT, INTEGER, FLOAT }, 1, new Object[] { P + "Path" }));
            l.add(new InsnNode(POP));
            m.instructions.insert(l);
            AroundPatch.define(c, "HyperPath", null);
            Around.SEARCH.proved(name);
            ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
            c.accept(w);
            return new ZipSwap.Result(w.toByteArray(), "a walking creature's whole search is one Blood call; shadow-verified at run time");
        } catch (Exception e) {
            String why = name.substring(name.lastIndexOf('/') + 1) + ": " + e.getMessage();
            Around.SEARCH.refuse(why);
            return new ZipSwap.Result(null, why);
        }
    }
}
