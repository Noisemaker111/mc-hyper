// Family "entity-tick.advancement-sight": after an advancement is done or undone, only what that can change is looked at (src/game/.../HyperSight, bridge/Sights).
// No Blood: what is left is a handful of the game's own objects. Every write of a criterion is told of, a mod's included.
package mchyper.patch;

import java.util.*;
import mchyper.bridge.Sights;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class SightPatch extends FamilyPatch implements Opcodes {
    private static final String A = "net/minecraft/advancements/", S = "net/minecraft/server/", PLAYER = S + "PlayerAdvancements", RULE = S + "advancements/AdvancementVisibilityEvaluator", PROGRESS = A + "AdvancementProgress", CRITERION = A + "CriterionProgress",
        NEEDS = A + "AdvancementRequirements", NODE = A + "AdvancementNode", N = "L" + NODE + ";", H = "L" + A + "AdvancementHolder;", P = "L" + PROGRESS + ";", TEST = "Ljava/util/function/Predicate;", OUT = "L" + RULE + "$Output;", STACK = "Lit/unimi/dsi/fastutil/Stack;",
        SET = "Ljava/util/Set;", OBJ = "Ljava/lang/Object;", BRIDGE = "mchyper/bridge/Sights", ASK = "(" + N + TEST + OUT;
    /** "name descriptor hash"; a second hash is NeoForge's build of the same code. */
    private static final Map<String, String> SHAPES = new HashMap<String, String>();
    static {
        SHAPES.put(PLAYER, "updateTreeVisibility (" + N + SET + SET + ")V 3f13f7f1794e1dde;;lambda$updateTreeVisibility$3 (" + N + ")Z 4bdc2849b4996f0d;;lambda$updateTreeVisibility$4 (" + SET + SET + N + "Z)V 645404971b2b4966;;getOrStartProgress (" + H + ")" + P + " 4ff617dda30776ca"
            + ";;startProgress (" + H + P + ")V 2843337c2e19c62a;;reload (L" + S + "ServerAdvancementManager;)V 35c8690568e0db06");
        SHAPES.put(RULE, "evaluateVisibility " + ASK + ")V b5c306e6eb1d4446;;evaluateVisibility (" + N + STACK + TEST + OUT + ")Z 3f275cacca6fd9e3;;evaluateVisibilityRule (L" + A + "Advancement;Z)L" + RULE + "$VisibilityRule; f3d3168c997ab8a9,3fe7840ded6765a6;;evaluateVisiblityForUnfinishedNode (" + STACK + ")Z 763c0534ba2e6174");
        SHAPES.put(PROGRESS, "isDone ()Z b01ab425c19ab042;;isCriterionDone (Ljava/lang/String;)Z c48dd42d3cacc316;;update (L" + NEEDS + ";)V 10251741073cea6f");
        SHAPES.put(CRITERION, "isDone ()Z c516d88f547520fa");
        SHAPES.put(NEEDS, "test (" + TEST + ")Z e67862cf4a103627;;anyMatch (Ljava/util/List;" + TEST + ")Z c48fdbd0c5865c56");
        SHAPES.put(NODE, "addChild (" + N + ")V 7809f2adffc3b090;;children ()Ljava/lang/Iterable; 824205b1982cec39");
        Sights.PART.needed = SHAPES.size();
    }

    @Override public String id() { return Sights.PART.id(); }

    @Override public boolean wants(String name, byte[] bytes) { return SHAPES.containsKey(name); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        try {
            for (String one : SHAPES.get(name).split(";;(?=\\w)")) {
                String[] p = one.split(" ");
                String why = Hooks.verified(loader, in, name, p[0], p[1], Arrays.asList(p[2].split(",")));
                if (!why.isEmpty()) throw new Exception(why);
            }
            ClassNode c = Hooks.node(in);
            String how = name.equals(PLAYER) ? player(in, c) : name.equals(PROGRESS) ? told(c, "requirements", "criteria") : name.equals(CRITERION) ? told(c, "obtained", null) : name.equals(NODE) ? node(c) : null;
            Sights.PART.proved(name);
            if (how == null) return new ZipSwap.Result(in, "shape proved unchanged");
            ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
            c.accept(w);
            return new ZipSwap.Result(w.toByteArray(), how);
        } catch (Exception e) {
            String why = name.substring(name.lastIndexOf('/') + 1) + ": " + e.getMessage();
            Sights.PART.refuse(why);
            return new ZipSwap.Result(null, why);
        }
    }

    private static final Set<String> SEEN_BY = new HashSet<String>(Arrays.asList("<init>", "reload", "flushDirty", "lambda$updateTreeVisibility$4")), PUT_BY = new HashSet<String>(Arrays.asList("startProgress", "reload"));

    private static String player(byte[] in, ClassNode c) throws Exception {
        for (FieldNode f : c.fields) if (f.name.equals("visible")) f.access = f.access & ~(ACC_PRIVATE | ACC_PROTECTED) | ACC_PUBLIC;
        for (MethodNode m : c.methods) for (AbstractInsnNode i : m.instructions) {
            if (!(i instanceof FieldInsnNode) || !((FieldInsnNode) i).owner.equals(PLAYER)) continue;
            String f = ((FieldInsnNode) i).name;
            boolean seen = f.equals("visible"), progress = f.equals("progress");
            if (seen && !SEEN_BY.contains(m.name)) throw new Exception(m.name + " also uses what is seen");
            if ((seen || progress) && i.getOpcode() == PUTFIELD && !m.name.equals("<init>")) throw new Exception(m.name + " replaces its " + f);
            if (!progress || i.getOpcode() != GETFIELD) continue;
            AbstractInsnNode next = Sym.real(i.getNext());
            if (next != null && next.getOpcode() == ARETURN) {
                String why = Hooks.handsOut(in, m, "progress");
                if (!why.isEmpty()) throw new Exception(why);
            }
            for (AbstractInsnNode k = next; k != null && !PUT_BY.contains(m.name); k = k.getNext()) if (k instanceof MethodInsnNode && ((MethodInsnNode) k).owner.equals("java/util/Map")) {
                if (!Arrays.asList("get", "containsKey", "forEach", "entrySet", "put").contains(((MethodInsnNode) k).name) || ((MethodInsnNode) k).name.equals("put") && !m.name.equals("flushDirty")) throw new Exception(m.name + " does " + ((MethodInsnNode) k).name + " to what is under way");
                break;
            }
        }
        c.fields.add(new FieldNode(ACC_PUBLIC | ACC_SYNTHETIC | ACC_TRANSIENT, "mchyper$sight", OBJ, null, null));
        int n = 0;
        for (MethodNode m : c.methods) for (AbstractInsnNode i : m.instructions.toArray()) {
            if (!(i instanceof MethodInsnNode) || !((MethodInsnNode) i).owner.equals(RULE)) continue;
            if (!m.name.equals("updateTreeVisibility") || !((MethodInsnNode) i).desc.equals(ASK + ")V")) throw new Exception(m.name + " asks what is seen another way");
            m.instructions.insertBefore(i, new VarInsnNode(ALOAD, 0));
            m.instructions.set(i, new MethodInsnNode(INVOKESTATIC, S + "HyperSight", "evaluate", ASK + "L" + PLAYER + ";)V", false));
            n++;
        }
        if (n != 1) throw new Exception("what is seen is asked " + n + " times");
        InsnList l = new InsnList(); // another set of advancements, and nothing done or seen
        l.add(new VarInsnNode(ALOAD, 0));
        l.add(new InsnNode(ACONST_NULL));
        l.add(new FieldInsnNode(PUTFIELD, PLAYER, "mchyper$sight", OBJ));
        Hooks.method(c, "reload", "(L" + S + "ServerAdvancementManager;)V").instructions.insert(l);
        AroundPatch.define(c, "HyperSight", null);
        return "after a change only what it can show or hide is looked at; shadow-verified at run time";
    }

    /** Every write of the field is told of. {@code held} is a map only the class itself may change, and only before it writes the field; the game hands it to nothing but its own writer. */
    private static String told(ClassNode c, String field, String held) throws Exception {
        for (FieldNode f : c.fields) if (f.name.equals(held)) f.access = f.access & ~(ACC_PRIVATE | ACC_PROTECTED) | ACC_PUBLIC;
        c.fields.add(new FieldNode(ACC_PUBLIC | ACC_SYNTHETIC | ACC_TRANSIENT, "mchyper$watch", OBJ, null, null));
        int n = 0;
        for (MethodNode m : c.methods) for (AbstractInsnNode i : m.instructions.toArray()) {
            if (!(i instanceof FieldInsnNode) || !((FieldInsnNode) i).owner.equals(c.name) || m.name.equals("<init>")) continue;
            FieldInsnNode f = (FieldInsnNode) i;
            if (f.name.equals(held)) {
                AbstractInsnNode next = Sym.real(i.getNext());
                if (i.getOpcode() == PUTFIELD || next != null && next.getOpcode() == ARETURN && Hooks.mixinOf(m) != null) throw new Exception(m.name + " gives its " + held + " another owner");
            }
            if (!f.name.equals(field) || i.getOpcode() != PUTFIELD) continue;
            if ((m.access & ACC_STATIC) != 0) continue; // made just now: nobody watches it yet
            InsnList l = new InsnList();
            l.add(new VarInsnNode(ALOAD, 0));
            l.add(new FieldInsnNode(GETFIELD, c.name, "mchyper$watch", OBJ));
            l.add(new MethodInsnNode(INVOKESTATIC, BRIDGE, "changed", "(" + OBJ + ")V", false));
            m.instructions.insert(i, l);
            n++;
        }
        if (n == 0) throw new Exception("nothing writes its " + field);
        return n + " writes of its " + field + " told of";
    }

    private static String node(ClassNode c) {
        MethodNode m = Hooks.method(c, "addChild", "(" + N + ")V");
        for (AbstractInsnNode i : m.instructions.toArray()) if (i.getOpcode() == RETURN) m.instructions.insertBefore(i, new MethodInsnNode(INVOKESTATIC, BRIDGE, "grew", "()V", false));
        return "a tree that grows is told of";
    }
}
