// Family "entity-tick.movement": an entity's step against the blocks around it and the block it stands on are one Blood call each
// (src/game/.../HyperMove, blood-dropin/movement.blood). Everything the kernel stands in for must be the game's own code.
package mchyper.patch;

import java.util.*;
import mchyper.bridge.Moves;
import mchyper.map.ShapeHash;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class MovePatch extends FamilyPatch implements Opcodes {
    private static final String W = "net/minecraft/world/", ENTITY = W + "entity/Entity", LEVEL = W + "level/Level", SECTION = W + "level/entity/EntitySection", GETTER = W + "level/CollisionGetter", SERVER = "net/minecraft/server/level/ServerLevel",
        MOVE = W + "entity/HyperMove", BRIDGE = "mchyper/bridge/Moves", VEC = "L" + W + "phys/Vec3;", BOX = "L" + W + "phys/AABB;", E = "L" + ENTITY + ";", SHAPE = "L" + W + "phys/shapes/VoxelShape;", AXIS = "Lnet/minecraft/core/Direction$Axis;",
        LIST = "Ljava/util/List;", CONTEXT = "L" + W + "level/BlockGetter;Lnet/minecraft/core/BlockPos;L" + W + "phys/shapes/CollisionContext;)" + SHAPE, STATE = "L" + W + "level/block/state/BlockState;", ACCESS = "L" + W + "level/entity/EntityAccess;",
        SUPPORT = "(" + E + BOX + ")Ljava/util/Optional;";

    /** Class to the methods that must be the game's own: "name descriptor hash", ";;" between them. "!name" must not be there: it would answer in another's place. */
    private static final Map<String, String> SHAPES = new HashMap<String, String>();
    /** The same for what liquids need; without these only a step near a liquid is the game's. */
    private static final Map<String, String> LIQUID = new HashMap<String, String>();
    static {
        SHAPES.put(ENTITY, "collide (" + VEC + ")" + VEC + " 3c17857520606d56;;collideBoundingBox (" + E + VEC + BOX + "L" + LEVEL + ";" + LIST + ")" + VEC + " 1caa1e4e5ddf0ad9;;collideWithShapes (" + VEC + BOX + LIST + ")" + VEC + " c8e7681eef4efb41;;"
            + "collectColliders (" + E + "L" + LEVEL + ";" + LIST + BOX + ")" + LIST + " 5ac82497103a65f7;;collectCandidateStepUpHeights (" + BOX + LIST + "FF)[F 2c80445707399e71;;canCollideWith (" + E + ")Z 2b829ba8527bbd11;;canBeCollidedWith ()Z 4011dcc031b9332b");
        SHAPES.put(GETTER, "getBlockCollisions (" + E + BOX + ")Ljava/lang/Iterable; 95ca7c83628df96d;;findSupportingBlock " + SUPPORT + " fb81ec4972a26c1d");
        SHAPES.put(W + "level/EntityGetter", "getEntityCollisions (" + E + BOX + ")" + LIST + " 1c2435b893fbe4d9");
        SHAPES.put(LEVEL, "getEntities (" + E + BOX + "Ljava/util/function/Predicate;)" + LIST + " 0eb41cf9ed46b732;;!getBlockCollisions;;!findSupportingBlock;;!getEntityCollisions");
        SHAPES.put(SERVER, "!getBlockCollisions;;!findSupportingBlock;;!getEntityCollisions");
        SHAPES.put(SECTION, "add (" + ACCESS + ")V 61ca478fffa1d572;;remove (" + ACCESS + ")Z 2436843b9d95a966");
        SHAPES.put(W + "phys/shapes/Shapes", "collide (" + AXIS + BOX + "Ljava/lang/Iterable;D)D 9b1ee227c8c0aeb3");
        SHAPES.put(W + "phys/shapes/VoxelShape", "collide (" + AXIS + BOX + "D)D 0a73cac527ca477d;;collideX (Lnet/minecraft/core/AxisCycle;" + BOX + "D)D 67339c22d6916116;;findIndex (" + AXIS + "D)I f220757b49b26756;;move (DDD)" + SHAPE + " 46a7bd820c2a258e");
        SHAPES.put(W + "level/block/state/BlockBehaviour$BlockStateBase", "getCollisionShape (" + CONTEXT + " cbb1ef5219322d25");
        SHAPES.put(W + "level/block/state/BlockBehaviour", "getCollisionShape (" + STATE + CONTEXT + " a1cec5c397a7984b;;getShape (" + STATE + CONTEXT + " 5111e02086a3c96e");
        Moves.needed = SHAPES.size();
        Moves.SPACE.needed = 3;
        String fluid = "L" + W + "level/material/FluidState;";
        LIQUID.put(W + "level/block/LiquidBlock", "getCollisionShape (" + STATE + CONTEXT + " 78a9c43f689a4551");
        LIQUID.put(W + "entity/LivingEntity", "canStandOnFluid (" + fluid + ")Z 4011dcc031b9332b");
        LIQUID.put(W + "phys/shapes/CollisionContext", "of (" + E + ")L" + W + "phys/shapes/CollisionContext; 3f5a5c7ccfa3c365");
        LIQUID.put(W + "phys/shapes/EntityCollisionContext", "canStandOnFluid (" + fluid + fluid + ")Z 499fe858bd232dcf;;<init> (" + E + ")V f2ec1db30120edfb");
    }

    @Override public String id() { return Moves.ID; }

    @Override public boolean wants(String name, byte[] bytes) { return SHAPES.containsKey(name) || LIQUID.containsKey(name); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        boolean must = SHAPES.containsKey(name);
        try {
            ClassNode c = Hooks.node(in);
            for (String one : (must ? SHAPES : LIQUID).get(name).split(";;")) {
                if (one.charAt(0) == '!') {
                    for (MethodNode m : c.methods) if (m.name.equals(one.substring(1))) throw new Exception("it answers " + m.name + " itself");
                    continue;
                }
                String[] p = one.split(" ");
                String is = ShapeHash.ofMethod(in, p[0], p[1]);
                if (!p[2].equals(is) && name.endsWith("$BlockStateBase")) {
                    String unread = Hooks.reached(in, c, p[0], p[1]);
                    Moves.asks = true;
                    Moves.once = unread.isEmpty();
                    Moves.proved(name, must);
                    return new ZipSwap.Result(in, "a mod answers for block shapes: the game is asked again about " + (unread.isEmpty() ? "each kind of block Blood uses" : "every block Blood uses; not read: " + unread));
                }
                if (p[2].equals(is)) continue;
                String why = Hooks.pinned(loader, in, name, p[0], p[1], p[2]);
                if (!why.isEmpty()) throw new Exception(why);
                if (name.equals(GETTER)) Moves.players = true;
                else Moves.asks = true;
            }
            String how = null;
            if (name.equals(GETTER) || name.equals(LEVEL) || name.equals(SERVER)) how = space(loader, in, c, name);
            if (name.equals(ENTITY)) how = entity(c);
            else if (name.equals(LEVEL)) {
                add(c, "mchyper$solids");
                how = "keeps the entities others can bump into" + (how == null ? "" : "; " + how);
            } else if (name.equals(SECTION)) how = section(c);
            Moves.proved(name, must);
            if (how == null) return new ZipSwap.Result(in, "shape proved unchanged");
            ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
            c.accept(w);
            return new ZipSwap.Result(w.toByteArray(), how);
        } catch (Exception e) {
            String why = name.substring(name.lastIndexOf('/') + 1) + ": " + e.getMessage();
            if (must) Moves.refuse(why);
            return new ZipSwap.Result(null, why);
        }
    }

    /** Room for a body, {@code noCollision}, asks Blood first; a mod's other code there leaves that one question to the game. */
    private static String space(ClassLoader loader, byte[] in, ClassNode c, String name) {
        String box = "(" + E + BOX + ")", why = "";
        if (!name.equals(GETTER)) {
            for (MethodNode m : c.methods) if (m.name.equals("noCollision") || m.name.equals("borderCollision")) why = "it answers " + m.name + " itself";
        } else {
            why = Hooks.pinned(loader, in, name, "noCollision", box + "Z", "c35482d4238861bf");
            if (why.isEmpty()) why = Hooks.pinned(loader, in, name, "borderCollision", box + SHAPE, "e40dcf36c04b298e");
        }
        if (!why.isEmpty()) {
            Moves.SPACE.refuse(name.substring(name.lastIndexOf('/') + 1) + ": " + why);
            return null;
        }
        Moves.SPACE.proved(name);
        if (!name.equals(GETTER)) return null;
        MethodNode m = Hooks.method(c, "noCollision", box + "Z"), edge = Hooks.method(c, "borderCollision", box + SHAPE);
        c.methods.add(AroundPatch.copy(m, "mchyper$noCollision"));
        if ((edge.access & ACC_PRIVATE) != 0) {
            edge.access = edge.access & ~ACC_PRIVATE | ACC_PUBLIC;
            for (MethodNode o : c.methods) for (AbstractInsnNode i : o.instructions) if (i.getOpcode() == INVOKESPECIAL && ((MethodInsnNode) i).name.equals("borderCollision")) ((MethodInsnNode) i).setOpcode(INVOKEINTERFACE);
        }
        InsnList l = new InsnList();
        LabelNode go = new LabelNode();
        AroundPatch.args(l, m);
        l.add(new MethodInsnNode(INVOKESTATIC, BRIDGE, "free", "(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)I", false));
        l.add(new InsnNode(DUP));
        l.add(new JumpInsnNode(IFLT, go));
        l.add(new InsnNode(IRETURN));
        l.add(go);
        l.add(new FrameNode(F_FULL, 3, new Object[] { name, ENTITY, W + "phys/AABB" }, 1, new Object[] { INTEGER }));
        l.add(new InsnNode(POP));
        m.instructions.insert(l);
        return "whether a box is free asks Blood first; shadow-verified at run time";
    }

    private static void add(ClassNode c, String name) { c.fields.add(new FieldNode(ACC_PUBLIC | ACC_SYNTHETIC | ACC_TRANSIENT, name, "Ljava/lang/Object;", null, null)); }

    private static String section(ClassNode c) {
        for (AbstractInsnNode i : Hooks.method(c, "add", "(" + ACCESS + ")V").instructions.toArray()) if (i.getOpcode() == RETURN) {
            InsnList l = new InsnList();
            l.add(new VarInsnNode(ALOAD, 1));
            l.add(new MethodInsnNode(INVOKESTATIC, BRIDGE, "added", "(Ljava/lang/Object;)V", false));
            Hooks.method(c, "add", "(" + ACCESS + ")V").instructions.insertBefore(i, l);
        }
        for (AbstractInsnNode i : Hooks.method(c, "remove", "(" + ACCESS + ")Z").instructions.toArray()) if (i.getOpcode() == IRETURN) {
            InsnList l = new InsnList();
            l.add(new VarInsnNode(ALOAD, 1));
            l.add(new MethodInsnNode(INVOKESTATIC, BRIDGE, "removed", "(ZLjava/lang/Object;)Z", false));
            Hooks.method(c, "remove", "(" + ACCESS + ")Z").instructions.insertBefore(i, l);
        }
        return "entities entering and leaving a section are reported";
    }

    private static String entity(ClassNode c) throws Exception {
        MethodNode collide = Hooks.method(c, "collide", "(" + VEC + ")" + VEC), init = Hooks.method(c, "<clinit>", "()V");
        if (init == null) throw new Exception("no class initialiser");
        int grounds = 0;
        for (MethodNode m : c.methods) for (AbstractInsnNode i : m.instructions.toArray()) {
            if (!(i instanceof MethodInsnNode) || !((MethodInsnNode) i).name.equals("findSupportingBlock") || !((MethodInsnNode) i).desc.equals(SUPPORT) || !((MethodInsnNode) i).owner.equals(LEVEL)) continue;
            m.instructions.set(i, new MethodInsnNode(INVOKESTATIC, MOVE, "standsOn", "(L" + LEVEL + ";" + SUPPORT.substring(1), false));
            grounds++;
        }
        // the game's own code under another name, for what Blood leaves to it and to compare with; this name asks Blood first
        MethodNode own = new MethodNode(ACC_PUBLIC | ACC_FINAL | ACC_SYNTHETIC, "mchyper$collide", collide.desc, null, null);
        collide.accept(own);
        c.methods.add(own);
        InsnList l = new InsnList();
        LabelNode stock = new LabelNode();
        l.add(new VarInsnNode(ALOAD, 0));
        l.add(new VarInsnNode(ALOAD, 1));
        l.add(new MethodInsnNode(INVOKESTATIC, MOVE, "collide", "(" + E + VEC + ")" + VEC, false));
        l.add(new InsnNode(DUP));
        l.add(new JumpInsnNode(IFNULL, stock));
        l.add(new InsnNode(ARETURN));
        l.add(stock);
        l.add(new FrameNode(F_FULL, 2, new Object[] { ENTITY, W + "phys/Vec3" }, 1, new Object[] { W + "phys/Vec3" }));
        l.add(new InsnNode(POP));
        collide.instructions.insert(l);
        add(c, "mchyper$solidIn");
        InsnList d = new InsnList();
        d.add(new MethodInsnNode(INVOKESTATIC, "java/lang/invoke/MethodHandles", "lookup", "()Ljava/lang/invoke/MethodHandles$Lookup;", false));
        d.add(new MethodInsnNode(INVOKESTATIC, BRIDGE, "define", "(Ljava/lang/invoke/MethodHandles$Lookup;)Z", false));
        d.add(new InsnNode(POP));
        d.add(new MethodInsnNode(INVOKESTATIC, MOVE, "start", "()V", false));
        init.instructions.insert(d);
        return "a movement step and " + grounds + " ground check(s) ask Blood first; shadow-verified at run time";
    }
}
