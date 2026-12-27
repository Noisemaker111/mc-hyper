// Two families under decaying leaves, both "No Blood": what is left of each is a few reads of Java objects and the game's own calls.
// "block-tick.leaf-distance": how far the next log is (LeavesBlock.updateDistance), with the distance a block has kept beside it and its chunk looked up once (src/game/.../HyperLeaves).
// "block-tick.neighbour-updates": an update nothing else is waiting for runs at once instead of going into the queue and out again (src/game/.../HyperUpdates). Same updates, same order.
package mchyper.patch;

import java.util.*;
import mchyper.bridge.Around;
import mchyper.bridge.Leaves;
import mchyper.map.ShapeHash;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class LeafPatch extends FamilyPatch implements Opcodes {
    private static final String W = "net/minecraft/world/level/", B = W + "block/", R = W + "redstone/", LEAVES = B + "LeavesBlock", BASE = B + "state/BlockBehaviour$BlockStateBase", LEVEL = W + "Level", UPDATER = R + "CollectingNeighborUpdater", MANY = UPDATER + "$MultiNeighborUpdate", ONE = UPDATER + "$ShapeUpdate",
        POS = "Lnet/minecraft/core/BlockPos;", STATE = "L" + B + "state/BlockState;", SIDE = "Lnet/minecraft/core/Direction;", ALL = "Ljava/util/OptionalInt;",
        DISTANCE = "(" + STATE + "L" + W + "LevelAccessor;" + POS + ")" + STATE, SHAPE = "(" + SIDE + STATE + POS + POS + "II)V", AROUND = "(" + POS + "L" + B + "Block;" + SIDE + ")V";
    private static final Map<String, String[]> SHAPES = new HashMap<String, String[]>();
    static {
        SHAPES.put(LEAVES, new String[] { "updateDistance " + DISTANCE + " 4f21659ff4a974a3", "getDistanceAt (" + STATE + ")I 01595279508c51df", "getOptionalDistanceAt (" + STATE + ")" + ALL + " f9b5b95db9816990,950c357c2989c824" });
        SHAPES.put(BASE, new String[0]);
        SHAPES.put(LEVEL, new String[] { "getBlockState (" + POS + ")" + STATE + " 8a57f44605dd820c", "getChunk (II)L" + W + "chunk/LevelChunk; fbfa499059124845" });
        SHAPES.put(UPDATER, new String[] { "shapeUpdate " + SHAPE + " f551abe0891e8b0f", "updateNeighborsAtExceptFromFacing " + AROUND + " 2fa6063fd367fa26", "runUpdates ()V 3da84027ff28bf9d",
            "addAndRun (" + POS + "L" + UPDATER + "$NeighborUpdates;)V 5f45edc629326745" });
        SHAPES.put(MANY, new String[] { "<init> (" + POS + "L" + B + "Block;" + SIDE + ")V 1aff3d1b8d9f3437", "runNext (L" + LEVEL + ";)Z f3cd159ffa0c5252" });
        SHAPES.put(ONE, new String[] { "<init> " + SHAPE + " 07cae88b5124859b", "runNext (L" + LEVEL + ";)Z 556c92c7a9b0f3a7" });
        Leaves.PART.needed = 2;
        Leaves.TOLD.needed = 3; // the two kinds of update load when the game first makes them, and until then it does
    }

    @Override public String id() { return Leaves.PART.id(); }

    @Override public boolean wants(String name, byte[] bytes) { return SHAPES.containsKey(name); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        Around.Part part = name.startsWith(UPDATER) ? Leaves.TOLD : Leaves.PART;
        try {
            for (String one : SHAPES.get(name)) {
                String[] p = one.split(" ");
                String why = Hooks.pinned(loader, in, name, p[0], p[1], Arrays.asList(p[2].split(",")));
                if (!why.isEmpty()) throw new Exception(why);
            }
            if (name.equals(LEVEL)) { Leaves.plain = true; return new ZipSwap.Result(in, "a level's look at a block is the game's own"); }
            if (name.equals(MANY) || name.equals(ONE)) { part.proved(name); return new ZipSwap.Result(in, "shape proved unchanged"); }
            ClassNode c = Hooks.node(in);
            if (name.equals(BASE)) c.fields.add(new FieldNode(ACC_PUBLIC | ACC_SYNTHETIC | ACC_TRANSIENT, "mchyper$leaf", "B", null, null));
            else if (name.equals(LEAVES)) {
                MethodNode m = Hooks.method(c, "updateDistance", DISTANCE);
                c.methods.add(AroundPatch.copy(m, "mchyper$updateDistance"));
                ahead(m, B + "HyperLeaves", "updateDistance", DISTANCE, new InsnNode(DUP), IFNULL, new InsnNode(ARETURN), new InsnNode(POP), B + "state/BlockState");
                m = Hooks.method(c, "getDistanceAt", "(" + STATE + ")I");
                c.methods.add(AroundPatch.copy(m, "mchyper$getDistanceAt"));
                m.instructions.clear();
                AroundPatch.args(m.instructions, m);
                m.instructions.add(new MethodInsnNode(INVOKESTATIC, B + "HyperLeaves", "distance", m.desc, false));
                m.instructions.add(new InsnNode(IRETURN));
                m.localVariables = null;
                AroundPatch.define(c, "HyperLeaves", null);
            } else {
                for (FieldNode f : c.fields) f.access = f.access & ~ACC_PRIVATE | ACC_PUBLIC;
                for (MethodNode m : c.methods) if (m.name.equals("runUpdates")) m.access = m.access & ~ACC_PRIVATE | ACC_PUBLIC;
                ahead(Hooks.method(c, "shapeUpdate", SHAPE), R + "HyperUpdates", "shape", "(L" + UPDATER + ";" + SHAPE.substring(1).replace(")V", ")Z"), null, IFEQ, new InsnNode(RETURN), null, null);
                ahead(Hooks.method(c, "updateNeighborsAtExceptFromFacing", AROUND), R + "HyperUpdates", "around", "(L" + UPDATER + ";" + AROUND.substring(1).replace(")V", ")Z"), null, IFEQ, new InsnNode(RETURN), null, null);
                AroundPatch.define(c, "HyperUpdates", null);
            }
            part.proved(name);
            ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
            c.accept(w);
            return new ZipSwap.Result(w.toByteArray(), part == Leaves.TOLD ? "an update nothing waits for runs at once" : "how far the next log is comes from what blocks keep; shadow-verified at run time");
        } catch (Exception e) {
            String why = name.substring(name.lastIndexOf('/') + 1) + ": " + e.getMessage();
            if (!name.equals(LEVEL)) part.refuse(why); // else each block is looked up the level's way, hooks and all
            return new ZipSwap.Result(null, why);
        }
    }

    /** Asks ours first: when it answers (`unless` does not jump) that is the method's answer, else the game's own code runs. */
    private static void ahead(MethodNode m, String owner, String name, String desc, AbstractInsnNode twice, int unless, AbstractInsnNode answer, AbstractInsnNode drop, String left) {
        InsnList l = new InsnList();
        LabelNode go = new LabelNode();
        AroundPatch.args(l, m);
        l.add(new MethodInsnNode(INVOKESTATIC, owner, name, desc, false));
        if (twice != null) l.add(twice);
        l.add(new JumpInsnNode(unless, go));
        l.add(answer);
        if (drop == null) { AroundPatch.first(m, l, go); return; }
        l.add(go);
        l.add(new FrameNode(F_SAME1, 0, null, 1, new Object[] { left }));
        l.add(drop);
        m.instructions.insert(l);
    }
}
