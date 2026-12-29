// Whether a method still is the game's own code once mods' mixins are looked past: every original instruction in order, and between them only calls into hooks that were read (known-hooks.txt) or that run anyway.
package mchyper.patch;

import java.io.InputStream;
import java.util.*;
import mchyper.map.ShapeHash;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

final class Hooks {
    private static final String MERGED = "Lorg/spongepowered/asm/mixin/transformer/meta/MixinMerged;", CALLBACK = "org/spongepowered/asm/mixin/injection/callback/";

    /** "mixin method hash" of each hook of a mod that was read and leaves Blood's answer right. */
    private static final Set<String> KNOWN = new HashSet<String>();

    static {
        try {
            java.io.BufferedReader r = new java.io.BufferedReader(new java.io.InputStreamReader(mchyper.agent.Resources.open("mchyper/known-hooks.txt"), "UTF-8"));
            for (String l; (l = r.readLine()) != null; ) if (!l.isEmpty() && !l.startsWith("#")) KNOWN.add(l);
            r.close();
        } catch (Exception e) {
            throw new IllegalStateException("known-hooks.txt", e);
        }
    }

    private Hooks() {}

    /** The class as the game's jar has it, before any mixin; null when the loader does not give it out. */
    static byte[] original(ClassLoader loader, String name) {
        try {
            InputStream in = loader.getResourceAsStream(name + ".class");
            if (in == null) return null;
            try {
                java.io.ByteArrayOutputStream out = new java.io.ByteArrayOutputStream();
                byte[] b = new byte[8192];
                for (int n; (n = in.read(b)) > 0; ) out.write(b, 0, n);
                return out.toByteArray();
            } finally { in.close(); }
        } catch (java.io.IOException e) { return null; }
    }

    static ClassNode node(byte[] b) {
        ClassNode c = new ClassNode();
        new ClassReader(b).accept(c, 0);
        return c;
    }

    static MethodNode method(ClassNode c, String name, String desc) {
        for (MethodNode m : c.methods) if (m.name.equals(name) && m.desc.equals(desc)) return m;
        return null;
    }

    /**
     * A public way in to `m`, "mchyper$open$" and its name, that calls it as its own class does. The method keeps the access it has: made public, a mod's
     * method of the same name would take its place, and made final too, a mod that opened it to override it could not load.
     */
    static void door(ClassNode c, MethodNode m) {
        boolean still = (m.access & Opcodes.ACC_STATIC) != 0, face = (c.access & Opcodes.ACC_INTERFACE) != 0;
        MethodNode d = new MethodNode(Opcodes.ASM9, Opcodes.ACC_PUBLIC | Opcodes.ACC_SYNTHETIC | m.access & Opcodes.ACC_STATIC, "mchyper$open$" + m.name, m.desc, null, null);
        int at = 0;
        if (!still) d.instructions.add(new VarInsnNode(Opcodes.ALOAD, at++));
        for (Type t : Type.getArgumentTypes(m.desc)) { d.instructions.add(new VarInsnNode(t.getOpcode(Opcodes.ILOAD), at)); at += t.getSize(); }
        d.instructions.add(new MethodInsnNode(still ? Opcodes.INVOKESTATIC : (m.access & Opcodes.ACC_PRIVATE) != 0 ? Opcodes.INVOKESPECIAL : face ? Opcodes.INVOKEINTERFACE : Opcodes.INVOKEVIRTUAL, c.name, m.name, m.desc, face));
        d.instructions.add(new InsnNode(Type.getReturnType(m.desc).getOpcode(Opcodes.IRETURN)));
        d.maxLocals = d.maxStack = Math.max(at, 2);
        c.methods.add(d);
    }

    /** The mixin class a method was merged from, or null when it is the class's own. */
    static String mixinOf(MethodNode m) {
        if (m.visibleAnnotations != null) for (AnnotationNode a : m.visibleAnnotations)
            if (a.desc.equals(MERGED)) return String.valueOf(a.values.get(a.values.indexOf("mixin") + 1));
        return null;
    }

    /**
     * "" when `name` in `now` is `stock` plus accepted hooks, else what is in the way. With `runs` the caller
     * still executes the method, so any hook may stay.
     */
    static String check(byte[] nowBytes, ClassNode now, ClassNode stock, String name, String desc, boolean runs) {
        MethodNode a = method(stock, name, desc), b = method(now, name, desc);
        if (a == null || b == null) return name + " is missing";
        String over = mixinOf(b);
        if (over != null) return accept(nowBytes, b, over, name);
        List<AbstractInsnNode> want = code(a), got = code(b);
        for (int k = 0; k < want.size() && k + 2 < got.size(); k++) {       // a field read of the game's sent through a hook: aload 0, swap, call
            AbstractInsnNode w = want.get(k), call = got.get(k + 2);
            if (same(w, got.get(k)) || w.getOpcode() != Opcodes.GETFIELD || !(call instanceof MethodInsnNode) || got.get(k).getOpcode() != Opcodes.ALOAD || got.get(k + 1).getOpcode() != Opcodes.SWAP) continue;
            FieldInsnNode f = (FieldInsnNode) w;
            MethodInsnNode m = (MethodInsnNode) call;
            MethodNode hook = m.owner.equals(now.name) && m.desc.equals("(L" + f.owner + ";)" + f.desc) ? method(now, m.name, m.desc) : null;
            if (hook == null || mixinOf(hook) == null) continue;
            String why = accept(nowBytes, hook, mixinOf(hook), name);
            if (!why.isEmpty()) return why;
            got.subList(k, k + 3).clear();
            got.add(k, w);
        }
        int i = 0;
        StringBuilder all = new StringBuilder();
        for (int k = 0; k < got.size(); k++) {
            AbstractInsnNode x = got.get(k);
            if (i < want.size() && same(want.get(i), x)) { i++; continue; }
            int call = i < want.size() ? wrapped(now, want.get(i), got, k, a.maxLocals) : -1;
            if (call >= 0) {
                MethodInsnNode through = (MethodInsnNode) got.get(call);
                MethodNode wrap = method(now, through.name, through.desc);
                String why = runs ? "" : accept(nowBytes, wrap, mixinOf(wrap), name);
                if (!why.isEmpty()) all.append(all.length() > 0 ? "; " : "").append(why);
                i++;
                k = call;
                continue;
            }
            String why = extra(nowBytes, now, stock, a, x, name, runs);
            if (!why.isEmpty()) all.append(all.length() > 0 ? "; " : "").append(why);
        }
        return i == want.size() ? all.toString() : name + " lost code of the game's";
    }

    /**
     * "" when a method is the code Blood was ported from, whose hash is one of {@code pins}: as it is, or, in this game's own copy, plus accepted hooks.
     * A class a mod made longer writes some constants another way, which changes the hash and nothing else. Else what is in the way.
     */
    static String pinned(ClassLoader loader, byte[] now, String cls, String name, String desc, Collection<String> pins) {
        String is = ShapeHash.ofMethod(now, name, desc);
        if (is != null && pins.contains(is)) return "";
        String other = name + " is not the code it was ported from (" + is + ")";
        byte[] jar = is == null ? null : original(loader, cls);
        if (jar == null || !pins.contains(String.valueOf(ShapeHash.ofMethod(jar, name, desc)))) return other;
        String why = check(now, node(now), node(jar), name, desc, false);
        return why.isEmpty() ? "" : other + ": " + why;
    }

    static String pinned(ClassLoader loader, byte[] now, String cls, String name, String desc, String pin) { return pinned(loader, now, cls, name, desc, Collections.singleton(pin)); }

    /**
     * Version-neutral structural verification: accepts exact pinned hashes (plus known-hooks.txt), OR on another Minecraft
     * version accepts the method when it exists with no unverified mixin/ASM modification relative to the game jar.
     */
    static String verified(ClassLoader loader, byte[] now, String cls, String name, String desc, Collection<String> pins) {
        String why = pinned(loader, now, cls, name, desc, pins);
        if (why.isEmpty()) return "";
        ClassNode c = node(now);
        // Never apply Mojang-named Hyper* glue to SRG-obfuscated classes (e.g. Forge 1.20.1 where Entity.level() is m_9236_()).
        if (VersionAdapter.isSrgClass(c) || VersionAdapter.mapping() == VersionAdapter.Mapping.LEGACY_MCP_SRG) return why;
        MethodNode m = method(c, name, desc);
        if (m == null || !Structural.hasNoMixin(c, m)) return why;
        byte[] jar = original(loader, cls);
        if (jar != null && !check(now, c, node(jar), name, desc, false).isEmpty()) return why;
        return "";
    }

    static String verified(ClassLoader loader, byte[] now, String cls, String name, String desc, String pin) {
        return verified(loader, now, cls, name, desc, Collections.singleton(pin));
    }

    /** "" when a method runs as the jar it came in has it, plus accepted hooks, whatever version that jar is; else what is in the way. */
    static String shipped(ClassLoader loader, byte[] now, String cls, String name, String desc) {
        byte[] jar = original(loader, cls);
        return jar == null ? cls + " is not given out as its jar has it" : check(now, node(now), node(jar), name, desc, false);
    }

    /**
     * Where, from {@code k} on, a hook is asked in place of the game's call {@code want}, or -1. A static hook gets the operation that may still make the call on
     * top of what the call takes; for an instance hook those are first put by in new locals (from {@code locals} on), to get `this` under them. Either may be
     * handed locals of the game's after that.
     */
    private static int wrapped(ClassNode now, AbstractInsnNode want, List<AbstractInsnNode> got, int k, int locals) {
        if (!(want instanceof MethodInsnNode) || want.getOpcode() == Opcodes.INVOKESPECIAL) return -1;
        String operation = "Lcom/llamalad7/mixinextras/injector/wrapoperation/Operation;";
        MethodInsnNode w = (MethodInsnNode) want;
        String takes = "(" + (w.getOpcode() == Opcodes.INVOKESTATIC ? "" : "L" + w.owner + ";") + w.desc.substring(1);
        int end = got.size(), first = k;
        while (k < end && got.get(k).getOpcode() >= Opcodes.ISTORE && got.get(k).getOpcode() <= Opcodes.ASTORE && ((VarInsnNode) got.get(k)).var >= locals) k++;
        int put = k - first;
        boolean instance = k < end && got.get(k).getOpcode() == Opcodes.ALOAD && ((VarInsnNode) got.get(k)).var == 0;
        if (instance) k++;
        if (put != (instance ? Type.getArgumentTypes(takes).length : 0)) return -1;
        for (int n = put - 1; n >= 0; n--, k++) {
            VarInsnNode store = (VarInsnNode) got.get(first + n);
            if (k >= end || got.get(k).getOpcode() != store.getOpcode() - Opcodes.ISTORE + Opcodes.ILOAD || ((VarInsnNode) got.get(k)).var != store.var) return -1;
        }
        if (k >= end || !(got.get(k) instanceof InvokeDynamicInsnNode) || !((InvokeDynamicInsnNode) got.get(k)).desc.equals("()" + operation)) return -1;
        for (k++; k < end && got.get(k).getOpcode() >= Opcodes.ILOAD && got.get(k).getOpcode() <= Opcodes.ALOAD && ((VarInsnNode) got.get(k)).var < locals; ) k++;
        if (k >= end || !(got.get(k) instanceof MethodInsnNode) || (got.get(k).getOpcode() == Opcodes.INVOKESTATIC) == instance) return -1;
        MethodInsnNode m = (MethodInsnNode) got.get(k);
        int close = takes.indexOf(')');
        if (!m.owner.equals(now.name) || !m.desc.startsWith(takes.substring(0, close) + operation) || !m.desc.endsWith(takes.substring(close))) return -1;
        MethodNode hook = method(now, m.name, m.desc);
        return hook != null && mixinOf(hook) != null ? k : -1;
    }

    /** The mods' code in this class that a method can come to, "; " between them, but for what was read (known-hooks.txt); "" when all of it was. */
    static String reached(byte[] bytes, ClassNode c, String name, String desc) {
        Map<String, MethodNode> own = new HashMap<String, MethodNode>();
        for (MethodNode m : c.methods) own.put(m.name + m.desc, m);
        StringBuilder all = new StringBuilder();
        Set<String> seen = new HashSet<String>(Collections.singleton(name + desc));
        for (Deque<String> next = new ArrayDeque<String>(seen); !next.isEmpty(); ) {
            MethodNode m = own.get(next.pop());
            if (m == null) continue;
            String mixin = mixinOf(m), why = mixin == null ? "" : accept(bytes, m, mixin, name);
            if (!why.isEmpty()) all.append(all.length() > 0 ? "; " : "").append(why.substring(why.lastIndexOf(": ") + 2));
            for (AbstractInsnNode i : m.instructions) {
                String to = null;
                if (i instanceof MethodInsnNode && ((MethodInsnNode) i).owner.equals(c.name)) to = ((MethodInsnNode) i).name + ((MethodInsnNode) i).desc;
                if (to != null && seen.add(to)) next.push(to);
                if (i instanceof InvokeDynamicInsnNode) for (Object a : ((InvokeDynamicInsnNode) i).bsmArgs)
                    if (a instanceof Handle && ((Handle) a).getOwner().equals(c.name) && seen.add(((Handle) a).getName() + ((Handle) a).getDesc())) next.push(((Handle) a).getName() + ((Handle) a).getDesc());
            }
        }
        return all.toString();
    }

    /** "" when a method hands out a field of the class only to mods' code that was read ({@code known-hooks.txt}, under the field's name), else what is in the way. */
    static String handsOut(byte[] bytes, MethodNode m, String field) { return accept(bytes, m, String.valueOf(mixinOf(m)), field); }

    private static String accept(byte[] bytes, MethodNode hook, String mixin, String target) {
        String id = mixin + " " + target + " " + ShapeHash.ofMethod(bytes, hook.name, hook.desc);
        return KNOWN.contains(id) ? "" : "a mod's hook not known to be harmless: " + id;
    }

    private static String extra(byte[] bytes, ClassNode now, ClassNode stock, MethodNode original, AbstractInsnNode x, String target, boolean runs) {
        if (x instanceof MethodInsnNode) {
            MethodInsnNode m = (MethodInsnNode) x;
            if (m.owner.startsWith(CALLBACK) || m.name.equals("<init>") && m.owner.startsWith("java/")) return "";
            MethodNode hook = m.owner.equals(now.name) ? method(now, m.name, m.desc) : null;
            String mixin = hook == null ? null : mixinOf(hook);
            if (mixin == null) return target + " also calls " + m.owner + "." + m.name;
            return runs ? "" : accept(bytes, hook, mixin, target);
        }
        if (x instanceof FieldInsnNode && (x.getOpcode() == Opcodes.PUTFIELD || x.getOpcode() == Opcodes.PUTSTATIC)) {
            FieldInsnNode f = (FieldInsnNode) x;
            boolean own = !f.owner.equals(now.name);
            for (FieldNode n : stock.fields) own |= n.name.equals(f.name);
            return own ? target + " also writes " + f.owner + "." + f.name : "";
        }
        if (x instanceof VarInsnNode && x.getOpcode() >= Opcodes.ISTORE && ((VarInsnNode) x).var < original.maxLocals) return target + " changes a local of the game's";
        if (x instanceof JumpInsnNode && x.getOpcode() != Opcodes.IFEQ && x.getOpcode() != Opcodes.IFNE) return target + " has another branch";
        if (x instanceof InvokeDynamicInsnNode || x instanceof IincInsnNode || x.getOpcode() == Opcodes.ATHROW || x.getOpcode() >= Opcodes.IASTORE && x.getOpcode() <= Opcodes.SASTORE)
            return target + " has other code (" + x.getOpcode() + ")";
        return "";
    }

    static List<AbstractInsnNode> code(MethodNode m) {
        List<AbstractInsnNode> l = new ArrayList<AbstractInsnNode>();
        for (AbstractInsnNode i : m.instructions) if (i.getOpcode() >= 0) l.add(i);
        return l;
    }

    static boolean same(AbstractInsnNode a, AbstractInsnNode b) {
        if (a.getOpcode() != b.getOpcode()) return false;
        if (a instanceof VarInsnNode) return ((VarInsnNode) a).var == ((VarInsnNode) b).var;
        if (a instanceof IntInsnNode) return ((IntInsnNode) a).operand == ((IntInsnNode) b).operand;
        if (a instanceof LdcInsnNode) return ((LdcInsnNode) a).cst.equals(((LdcInsnNode) b).cst);
        if (a instanceof TypeInsnNode) return ((TypeInsnNode) a).desc.equals(((TypeInsnNode) b).desc);
        if (a instanceof IincInsnNode) return ((IincInsnNode) a).var == ((IincInsnNode) b).var && ((IincInsnNode) a).incr == ((IincInsnNode) b).incr;
        if (a instanceof FieldInsnNode) { FieldInsnNode x = (FieldInsnNode) a, y = (FieldInsnNode) b; return x.owner.equals(y.owner) && x.name.equals(y.name) && x.desc.equals(y.desc); }
        if (a instanceof MethodInsnNode) { MethodInsnNode x = (MethodInsnNode) a, y = (MethodInsnNode) b; return x.owner.equals(y.owner) && x.name.equals(y.name) && x.desc.equals(y.desc); }
        if (a instanceof InvokeDynamicInsnNode) {
            InvokeDynamicInsnNode x = (InvokeDynamicInsnNode) a, y = (InvokeDynamicInsnNode) b;
            return x.name.equals(y.name) && x.desc.equals(y.desc) && x.bsm.equals(y.bsm) && Arrays.equals(x.bsmArgs, y.bsmArgs);
        }
        return true;
    }
}
