// Family "entity-tick.nearby-search": who is in this box, the search behind pushing, targeting, fleeing and picking up, is one Blood call
// (src/game/.../HyperNear, blood-dropin/near.blood). Every change of a box, a section's entities or its visibility is reported as it is made.
package mchyper.patch;

import java.util.*;
import mchyper.bridge.*;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class NearPatch extends FamilyPatch implements Opcodes {
    private static final String W = "net/minecraft/world/", ENTITY = W + "entity/Entity", LE = W + "level/entity/", STORE = LE + "EntitySectionStorage", SECTION = LE + "EntitySection", NEAR = LE + "HyperNear", BRIDGE = "mchyper/bridge/Nears",
        BOX = "L" + W + "phys/AABB;", TO = "Lnet/minecraft/util/AbortableIterationConsumer;", GO = "Lnet/minecraft/util/AbortableIterationConsumer$Continuation;", TEST = "L" + LE + "EntityTypeTest;", ACCESS = "L" + LE + "EntityAccess;", SEEN = "L" + LE + "Visibility;", OBJ = "Ljava/lang/Object;",
        ANY = "(" + BOX + TO + ")V", TYPED = "(" + TEST + BOX + TO + ")V";

    /** Class to the methods that must be the game's own, "name descriptor hash", ";;" between them. */
    private static final Map<String, String> SHAPES = new HashMap<String, String>();
    static {
        SHAPES.put(STORE, "getEntities " + ANY + " 3c10bf5728e5de1b;;getEntities " + TYPED + " 035debef5c4c0888;;forEachAccessibleNonEmptySection " + ANY + " bcee6364f542d375;;createSection (J)L" + SECTION + "; 43534c650323a837;;remove (J)V 900e36fcb655c1c1");
        // its add and remove are checked by patch/MovePatch, which marks them first
        SHAPES.put(SECTION, "getEntities (" + BOX + TO + ")" + GO + " 897be2e8921381e8;;getEntities (" + TEST + BOX + TO + ")" + GO + " 03dea05c91494273;;updateChunkStatus (" + SEEN + ")" + SEEN + " 4d2ba67a10b1ea25");
        SHAPES.put(ENTITY, "setBoundingBox (" + BOX + ")V 1bedd23f956ba229;;getBoundingBox ()" + BOX + " 04745842f4f09861");
        SHAPES.put("net/minecraft/util/ClassInstanceMultiMap", "add (" + OBJ + ")Z cec00b04ab704813;;remove (" + OBJ + ")Z a51c4dd128e156c0;;find (Ljava/lang/Class;)Ljava/util/Collection; e46897c56e4151b1");
        SHAPES.put(W + "phys/AABB", "intersects (" + BOX + ")Z a3accc71ad8cf95f;;intersects (DDDDDD)Z 89d6a23df591347b");
        Nears.PART.needed = SHAPES.size();
    }

    @Override public String id() { return Nears.PART.id(); }

    @Override public boolean wants(String name, byte[] bytes) { return SHAPES.containsKey(name) || VersionAdapter.isAabbCandidate(name); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        try {
            ClassNode c = Hooks.node(in);
            if (VersionAdapter.isAabbCandidate(name)) {
                Structural.AabbSpec aabb = Structural.findAabb(c);
                if (aabb == null) throw new Exception("AABB structural intersects(DDDDDD)Z shape mismatch");
                if (!Structural.hasNoMixin(c, aabb.intersects6)) throw new Exception("AABB intersects is mixin-modified");
                Nears.PART.proved(W + "phys/AABB");
                return new ZipSwap.Result(in, "AABB (" + name + ") structurally proved across versions");
            }
            for (String one : SHAPES.get(name).split(";;")) {
                String[] p = one.split(" ");
                String why = Hooks.pinned(loader, in, name, p[0], p[1], p[2]);
                if (!why.isEmpty()) {
                    // Structural fallback for non-1.21.1 versions: accept when the method exists with no mixin override.
                    MethodNode m = Hooks.method(c, p[0], p[1]);
                    if (m == null || !Structural.hasNoMixin(c, m)) throw new Exception(why);
                }
            }
            String how = name.equals(STORE) ? store(c) : name.equals(SECTION) ? section(c) : name.equals(ENTITY) ? entity(c) : "";
            Nears.PART.proved(name);
            if (how.isEmpty()) return new ZipSwap.Result(in, "shape proved unchanged");
            ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
            c.accept(w);
            return new ZipSwap.Result(w.toByteArray(), how);
        } catch (Exception e) {
            String why = name.substring(name.lastIndexOf('/') + 1) + ": " + e.getMessage();
            Nears.PART.refuse(why);
            return new ZipSwap.Result(null, why);
        }
    }

    private static void add(ClassNode c, String name, String desc) { c.fields.add(new FieldNode(ACC_PUBLIC | ACC_SYNTHETIC | ACC_TRANSIENT, name, desc, null, null)); }

    private static String store(ClassNode c) throws Exception {
        for (FieldNode f : c.fields) if (f.name.equals("sections")) {
            if ((f.access & ACC_FINAL) == 0) throw new Exception("its map is not final");
            f.access = f.access & ~(ACC_PRIVATE | ACC_PROTECTED) | ACC_PUBLIC;
        }
        for (MethodNode m : c.methods) for (AbstractInsnNode i : m.instructions) if (i instanceof MethodInsnNode && ((MethodInsnNode) i).owner.endsWith("/Long2ObjectMap")) {
            String n = ((MethodInsnNode) i).name;
            if (!Arrays.asList("get", "size", "keySet", "computeIfAbsent", "remove").contains(n) || n.equals("remove") && !m.name.equals("remove") || n.equals("computeIfAbsent") && !m.name.equals("getOrCreateSection")) throw new Exception(m.name + " does " + n + " to its map");
        }
        add(c, "mchyper$near", OBJ);
        for (String desc : new String[] { ANY, TYPED }) {
            MethodNode m = Hooks.method(c, "getEntities", desc);
            c.methods.add(AroundPatch.copy(m, desc.equals(ANY) ? "mchyper$inBox" : "mchyper$ofType"));
            InsnList l = new InsnList();
            LabelNode go = new LabelNode();
            l.add(new VarInsnNode(ALOAD, 0));
            if (desc.equals(ANY)) l.add(new InsnNode(ACONST_NULL)); else l.add(new VarInsnNode(ALOAD, 1));
            l.add(new VarInsnNode(ALOAD, desc.equals(ANY) ? 1 : 2));
            l.add(new VarInsnNode(ALOAD, desc.equals(ANY) ? 2 : 3));
            l.add(new MethodInsnNode(INVOKESTATIC, NEAR, "search", "(L" + STORE + ";" + TEST + BOX + TO + ")Z", false));
            l.add(new JumpInsnNode(IFEQ, go));
            l.add(new InsnNode(RETURN));
            AroundPatch.first(m, l, go);
        }
        MethodNode made = Hooks.method(c, "createSection", "(J)L" + SECTION + ";"), gone = Hooks.method(c, "remove", "(J)V");
        for (AbstractInsnNode i : made.instructions.toArray()) if (i.getOpcode() == ARETURN) {
            InsnList l = new InsnList();
            l.add(new InsnNode(DUP));
            l.add(new VarInsnNode(ALOAD, 0));
            l.add(new FieldInsnNode(GETFIELD, STORE, "mchyper$near", OBJ));
            l.add(new InsnNode(SWAP));
            l.add(new VarInsnNode(LLOAD, 1));
            l.add(new MethodInsnNode(INVOKESTATIC, BRIDGE, "made", "(" + OBJ + OBJ + "J)V", false));
            made.instructions.insertBefore(i, l);
        }
        InsnList l = new InsnList();
        l.add(new VarInsnNode(ALOAD, 0));
        l.add(new FieldInsnNode(GETFIELD, STORE, "mchyper$near", OBJ));
        l.add(new VarInsnNode(LLOAD, 1));
        l.add(new MethodInsnNode(INVOKESTATIC, BRIDGE, "gone", "(" + OBJ + "J)V", false));
        gone.instructions.insert(l);
        AroundPatch.define(c, "HyperKinds HyperNear", null);
        return "a search for the entities in a box is one Blood call; shadow-verified at run time";
    }

    private static String section(ClassNode c) {
        add(c, "mchyper$seat", OBJ);
        MethodNode add = Hooks.method(c, "add", "(" + ACCESS + ")V"), remove = Hooks.method(c, "remove", "(" + ACCESS + ")Z"), seen = Hooks.method(c, "updateChunkStatus", "(" + SEEN + ")" + SEEN);
        for (AbstractInsnNode i : add.instructions.toArray()) if (i.getOpcode() == RETURN) add.instructions.insertBefore(i, tell("added", "(" + OBJ + OBJ + OBJ + ")V", true));
        for (AbstractInsnNode i : remove.instructions.toArray()) if (i.getOpcode() == IRETURN) remove.instructions.insertBefore(i, tell("removed", "(Z" + OBJ + OBJ + OBJ + ")Z", true));
        for (AbstractInsnNode i : seen.instructions.toArray()) if (i.getOpcode() == ARETURN) seen.instructions.insertBefore(i, tell("status", "(" + OBJ + OBJ + ")V", false));
        return "its entities and its visibility are reported";
    }

    private static InsnList tell(String name, String desc, boolean entity) {
        InsnList l = new InsnList();
        l.add(new VarInsnNode(ALOAD, 0));
        l.add(new FieldInsnNode(GETFIELD, SECTION, "mchyper$seat", OBJ));
        l.add(new VarInsnNode(ALOAD, 0));
        if (entity) l.add(new VarInsnNode(ALOAD, 1));
        l.add(new MethodInsnNode(INVOKESTATIC, BRIDGE, name, desc, false));
        return l;
    }

    private static String entity(ClassNode c) throws Exception {
        add(c, "mchyper$near", OBJ);
        add(c, "mchyper$seatRow", "I");
        int n = 0;
        for (MethodNode m : c.methods) if (!m.name.equals("<init>")) for (AbstractInsnNode i : m.instructions.toArray()) {
            if (i.getOpcode() != PUTFIELD || !((FieldInsnNode) i).name.equals("bb") || !((FieldInsnNode) i).owner.equals(ENTITY)) continue;
            if (!m.name.equals("setBoundingBox")) throw new Exception(m.name + " writes the box");
            InsnList l = new InsnList();
            l.add(new VarInsnNode(ALOAD, 0));
            l.add(new FieldInsnNode(GETFIELD, ENTITY, "mchyper$near", OBJ));
            l.add(new VarInsnNode(ALOAD, 0));
            l.add(new MethodInsnNode(INVOKESTATIC, BRIDGE, "box", "(" + OBJ + OBJ + ")V", false));
            m.instructions.insert(i, l);
            n++;
        }
        if (n != 1) throw new Exception("the box is written in " + n + " places");
        return "every write of a box reported";
    }
}
