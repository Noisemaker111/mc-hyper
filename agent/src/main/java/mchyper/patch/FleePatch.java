// Family "entity-tick.flee-search": what a creature flees from (AvoidEntityGoal.canUse) is looked for only among the kinds its rule can accept
// (src/game/.../HyperFlee, HyperKinds). What a rule can accept is read from the rule's own code, whichever mod it is from (bridge/Rules).
package mchyper.patch;

import java.util.*;
import mchyper.bridge.*;
import mchyper.map.ShapeHash;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class FleePatch extends FamilyPatch implements Opcodes {
    private static final String W = "net/minecraft/world/", LIVING = W + "entity/LivingEntity", GOALS = W + "entity/ai/goal/", GOAL = GOALS + "AvoidEntityGoal", LEVEL = W + "level/Level", RULE = "Ljava/util/function/Predicate;", LIST = "Ljava/util/List;",
        ASKED = "(Ljava/lang/Class;L" + W + "phys/AABB;" + RULE + ")" + LIST, CONDITIONS = W + "entity/ai/targeting/TargetingConditions";

    /** Class to the methods that must be the game's own, "name descriptor hash", ";;" between them; "!name" must not be there. */
    private static final Map<String, String> SHAPES = new HashMap<String, String>();
    static {
        SHAPES.put(GOAL, "canUse ()Z 1ead31c0764d9462");
        SHAPES.put(CONDITIONS, "test (L" + LIVING + ";L" + LIVING + ";)Z 90e25a5946e2dea7");
        SHAPES.put(LIVING, "canBeSeenByAnyone ()Z 415e094b7ff0fd75");
        SHAPES.put(W + "level/EntityGetter", "getEntitiesOfClass " + ASKED + " 001c8ea9522f87cb;;getNearestEntity (" + LIST + "L" + CONDITIONS + ";L" + LIVING + ";DDD)L" + LIVING + "; 5d984c96a3f17ffd");
        SHAPES.put(LEVEL, "!getEntitiesOfClass;;!getNearestEntity");
        SHAPES.put("net/minecraft/server/level/ServerLevel", "!getEntitiesOfClass;;!getNearestEntity");
        Nears.FLEE.needed = SHAPES.size();
    }

    @Override public String id() { return Nears.FLEE.id(); }

    @Override public int needs() { return Classes.RULES; }

    @Override public boolean leansOn(String name) { return SHAPES.containsKey(name); }

    @Override public boolean wants(String name, byte[] bytes) { return true; }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        ClassNode c = Hooks.node(in);
        String how = "", no = null;
        if (SHAPES.containsKey(name)) try {
            for (String one : SHAPES.get(name).split(";;")) {
                if (one.charAt(0) == '!') {
                    for (MethodNode m : c.methods) if (m.name.equals(one.substring(1))) throw new Exception("it answers " + m.name + " itself");
                    continue;
                }
                String[] p = one.split(" ");
                String is = ShapeHash.ofMethod(in, p[0], p[1]);
                if (p[2].equals(is)) continue;
                String why = is == null ? "missing" : Hooks.check(loader, in, c, p[0], p[1]);
                if (!why.isEmpty()) throw new Exception(p[0] + " is not the code it was ported from (" + is + "): " + why);
            }
            if (name.equals(GOAL)) how = goal(c);
            Nears.FLEE.proved(name);
        } catch (Exception e) {
            Nears.FLEE.refuse(no = name.substring(name.lastIndexOf('/') + 1) + ": " + e.getMessage());
        }
        int rules = (c.version & 0xffff) < V1_8 ? 0 : rules(c);
        if (how.isEmpty() && rules == 0) return no != null ? new ZipSwap.Result(null, no) : SHAPES.containsKey(name) ? new ZipSwap.Result(in, "shape proved unchanged") : null;
        ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
        c.accept(w);
        return new ZipSwap.Result(w.toByteArray(), (no == null ? how : no + "; ") + (rules > 0 ? rules + " rule(s) that accept only one class" : ""));
    }

    private static String goal(ClassNode c) throws Exception {
        MethodInsnNode ask = null;
        for (AbstractInsnNode i : Hooks.method(c, "canUse", "()Z").instructions) if (i instanceof MethodInsnNode && ((MethodInsnNode) i).name.equals("getEntitiesOfClass") && ((MethodInsnNode) i).desc.equals(ASKED)) {
            if (ask != null) throw new Exception("canUse searches twice");
            ask = (MethodInsnNode) i;
        }
        if (ask == null || !ask.owner.equals(LEVEL)) throw new Exception("canUse searches another way");
        InsnList l = Hooks.method(c, "canUse", "()Z").instructions;
        l.insertBefore(ask, new VarInsnNode(ALOAD, 0));
        l.set(ask, new MethodInsnNode(INVOKESTATIC, GOALS + "HyperFlee", "near", "(L" + LEVEL + ";" + ASKED.substring(1).replace(")" + LIST, "L" + GOAL + ";)" + LIST), false));
        for (FieldNode f : c.fields) if (f.name.equals("avoidEntityTargeting") || f.name.equals("predicateOnAvoidEntity")) {
            if ((f.access & ACC_FINAL) == 0) throw new Exception(f.name + " is not final");
            f.access = f.access & ~(ACC_PRIVATE | ACC_PROTECTED) | ACC_PUBLIC;
        }
        c.fields.add(new FieldNode(ACC_PUBLIC | ACC_SYNTHETIC | ACC_TRANSIENT, "mchyper$only", "Ljava/lang/Object;", null, null));
        AroundPatch.define(c, "HyperFlee", null);
        return "only what its rule can accept is looked at; shadow-verified at run time; ";
    }

    /** Tells Rules of each rule made here whose code begins by turning away all that is not of one class. */
    private static int rules(ClassNode c) {
        int n = 0;
        for (MethodNode m : c.methods) for (AbstractInsnNode i : m.instructions.toArray()) {
            if (!(i instanceof InvokeDynamicInsnNode)) continue;
            InvokeDynamicInsnNode d = (InvokeDynamicInsnNode) i;
            if (!d.name.equals("test") || !d.desc.endsWith(")" + RULE) || !d.bsm.getOwner().equals("java/lang/invoke/LambdaMetafactory") || !(d.bsmArgs[1] instanceof Handle)) continue;
            Handle h = (Handle) d.bsmArgs[1];
            MethodNode body = h.getOwner().equals(c.name) ? Hooks.method(c, h.getName(), h.getDesc()) : null;
            String only = body == null ? null : only(body);
            if (only == null) continue;
            InsnList l = new InsnList();
            l.add(new LdcInsnNode(only.replace('/', '.')));
            l.add(new LdcInsnNode(Type.getObjectType(c.name)));
            l.add(new MethodInsnNode(INVOKESTATIC, "mchyper/bridge/Rules", "made", "(" + RULE + "Ljava/lang/String;Ljava/lang/Class;)" + RULE, false));
            m.instructions.insert(i, l);
            n++;
        }
        return n;
    }

    /** The class {@code body} asks its last argument for before all else, answering no to any other; or null. */
    static String only(MethodNode body) {
        Type[] args = Type.getArgumentTypes(body.desc);
        if (args.length == 0 || args[args.length - 1].getSort() != Type.OBJECT || !body.desc.endsWith(")Z")) return null;
        int at = (body.access & ACC_STATIC) != 0 ? 0 : 1;
        for (int i = 0; i < args.length - 1; i++) at += args[i].getSize();
        AbstractInsnNode load = Sym.real(body.instructions.getFirst()), is = load == null ? null : Sym.real(load.getNext()), then = is == null ? null : Sym.real(is.getNext());
        if (then == null || load.getOpcode() != ALOAD || ((VarInsnNode) load).var != at || is.getOpcode() != INSTANCEOF || ((TypeInsnNode) is).desc.charAt(0) == '[') return null;
        for (TryCatchBlockNode t : body.tryCatchBlocks) if (t != null) return null;
        if (then.getOpcode() != IRETURN) {
            if (then.getOpcode() != IFEQ) return null;
            AbstractInsnNode no = Sym.real(((JumpInsnNode) then).label), out = no == null ? null : Sym.real(no.getNext());
            if (out == null || no.getOpcode() != ICONST_0 || out.getOpcode() != IRETURN) return null;
        }
        return ((TypeInsnNode) is).desc;
    }
}
