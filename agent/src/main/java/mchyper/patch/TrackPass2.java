// Tracking pass 2 hooks: wraps the tracker's watcher set where its constructor stores it, and puts a write barrier on the entity's position field (by retransforming its declaring class once the shape is proved).
package mchyper.patch;

import java.lang.instrument.ClassFileTransformer;
import java.lang.instrument.Instrumentation;
import java.security.ProtectionDomain;
import java.util.*;
import java.util.concurrent.ConcurrentHashMap;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class TrackPass2 implements Opcodes {
    private TrackPass2() {}

    static final String STORE = "mchyper/bridge/TrackStore";

    /** Set by the agent (and by tests running under a test agent); null leaves pass 2 off. */
    public static volatile Instrumentation inst;

    /** Specs proved when a sweep was rewritten, by tracker class (internal name); the tracker loads after its sweep class. */
    static final Map<String, TrackShape.Spec> specs = new ConcurrentHashMap<String, TrackShape.Spec>();
    /** Tracker classes whose constructors now wrap the watcher set: loader identity + ":" + name. */
    static final Set<String> wrapped = Collections.newSetFromMap(new ConcurrentHashMap<String, Boolean>());

    static String key(ClassLoader l, String name) { return System.identityHashCode(l) + ":" + name; }

    public static boolean wrappedIn(ClassLoader l, String name) { return wrapped.contains(key(l, name)); }

    /**
     * The tracker class as it is defined: every store of the watcher-set field goes through TrackStore.wrapSeen. Only when the field
     * is private (nothing outside the class can store another set) and interface-typed (the wrapper is assignable). Null = unchanged.
     */
    public static byte[] wrapSeen(ClassLoader loader, String name, byte[] bytes) {
        TrackShape.Spec s = specs.get(name);
        if (s == null || s.p2fail != null || inst == null) return null;
        ClassNode cn = new ClassNode();
        new ClassReader(bytes).accept(cn, 0);
        FieldNode fn = null;
        for (FieldNode f : cn.fields) if (f.name.equals(s.seenField) && f.desc.equals(s.seenFieldDesc)) fn = f;
        if (fn == null || (fn.access & ACC_PRIVATE) == 0 || (fn.access & ACC_STATIC) != 0) { s.p2fail = "the watcher-set field is not a private instance field"; return null; }
        int n = 0;
        for (MethodNode m : cn.methods)
            for (AbstractInsnNode p = m.instructions.getFirst(); p != null; p = p.getNext()) {
                if (p.getOpcode() != PUTFIELD) continue;
                FieldInsnNode f = (FieldInsnNode) p;
                if (!f.owner.equals(name) || !f.name.equals(s.seenField)) continue;
                InsnList w = new InsnList();
                w.add(new MethodInsnNode(INVOKESTATIC, STORE, "wrapSeen", "(Ljava/lang/Object;)Ljava/lang/Object;", false));
                w.add(new TypeInsnNode(CHECKCAST, Type.getType(f.desc).getInternalName()));
                m.instructions.insertBefore(p, w);
                n++;
            }
        if (n == 0) { s.p2fail = "the watcher-set field is never stored"; return null; }
        ClassWriter cw = new ClassWriter(ClassWriter.COMPUTE_MAXS);
        cn.accept(cw);
        wrapped.add(key(loader, name));
        return cw.toByteArray();
    }

    /** The field a trivial getter returns ({@code aload_0; getfield; areturn} on its own class), or null. */
    static FieldInsnNode trivialGetter(ClassNode c, String name, String desc) {
        MethodNode m = Sym.find(c, name, desc);
        if (m == null || (m.access & (ACC_STATIC | ACC_ABSTRACT)) != 0) return null;
        AbstractInsnNode a = Sym.real(m.instructions.getFirst());
        AbstractInsnNode g = a == null ? null : Sym.real(a.getNext());
        AbstractInsnNode r = g == null ? null : Sym.real(g.getNext());
        if (a == null || a.getOpcode() != ALOAD || ((VarInsnNode) a).var != 0) return null;
        if (g == null || g.getOpcode() != GETFIELD || !((FieldInsnNode) g).owner.equals(c.name) || !((FieldInsnNode) g).desc.equals(Type.getReturnType(desc).getDescriptor())) return null;
        if (r == null || r.getOpcode() != ARETURN) return null;
        return (FieldInsnNode) g;
    }

    /** Class names (internal) whose position field now has the barrier, by loader identity. */
    static final Map<String, String> barriers = new ConcurrentHashMap<String, String>();

    /**
     * Puts the barrier on the entity class that declares what the proved position read reads: the getter's declaring class D must
     * return a private field of D; every write of that field in D outside constructors then calls TrackStore.moved(entity, value)
     * first. Returns {getter owner, getter name} for the override check (or {null, null} for a direct field), or throws why not.
     */
    public static String[] barrier(TrackShape.Spec s, Class<?> entityClass) throws Exception {
        if (inst == null || !inst.isRetransformClassesSupported()) throw new Exception("the JVM cannot retransform classes");
        String getOwner = s.pos.k == Sym.Val.K.CALL ? s.pos.owner : null;
        // the declaring class: walk up from the runtime entity class to the static owner, then on to the class declaring the member
        Class<?> d = null;
        String member = s.pos.name, owner = s.pos.owner;
        for (Class<?> k = entityClass; k != null; k = k.getSuperclass()) if (k.getName().replace('.', '/').equals(owner)) { d = k; break; }
        if (d == null) throw new Exception(entityClass.getName() + " is not a " + owner);
        for (; d != null; d = d.getSuperclass()) {
            ClassNode cn = TrackSweep.classes(d.getClassLoader()).get(d.getName().replace('.', '/'));
            if (cn == null) throw new Exception("cannot read " + d.getName());
            if (getOwner != null ? Sym.find(cn, member, s.pos.desc) != null : hasField(cn, member)) break;
        }
        if (d == null) throw new Exception(member + " not declared on " + owner + " or above");
        if (!mchyper.bridge.Bridge.visibleFrom(d.getClassLoader())) throw new Exception(d.getName() + "'s loader does not resolve the bridge classes to the agent's");
        final String dn = d.getName().replace('.', '/');
        final String gName = getOwner != null ? member : null, gDesc = getOwner != null ? s.pos.desc : null;
        final String fieldIfDirect = getOwner == null ? member : null;
        final Class<?> target = d;
        final String[] result = new String[2];
        ClassFileTransformer t = new ClassFileTransformer() {
            @Override public byte[] transform(ClassLoader loader, String name, Class<?> redefined, ProtectionDomain pd, byte[] bytes) {
                if (redefined != target) return null;
                try {
                    ClassNode cn = new ClassNode();
                    new ClassReader(bytes).accept(cn, 0);
                    String field = fieldIfDirect, fdesc = null;
                    if (gName != null) {
                        FieldInsnNode g = trivialGetter(cn, gName, gDesc);
                        if (g == null) { result[1] = "the position getter " + gName + gDesc + " is not a plain field read"; return null; }
                        field = g.name;
                        fdesc = g.desc;
                    }
                    FieldNode fn = null;
                    for (FieldNode f : cn.fields) if (f.name.equals(field) && (fdesc == null || f.desc.equals(fdesc))) fn = f;
                    if (fn == null || (fn.access & ACC_PRIVATE) == 0 || (fn.access & ACC_STATIC) != 0) {
                        result[1] = "the position field " + field + " is not a private instance field, so code outside " + name + " may write it";
                        return null;
                    }
                    int n = 0;
                    for (MethodNode m : cn.methods) {
                        if (m.name.equals("<init>")) continue; // an entity under construction is in no tracker yet
                        for (AbstractInsnNode p = m.instructions.getFirst(); p != null; p = p.getNext()) {
                            if (p.getOpcode() != PUTFIELD) continue;
                            FieldInsnNode f = (FieldInsnNode) p;
                            if (!f.owner.equals(name) || !f.name.equals(fn.name)) continue;
                            InsnList w = new InsnList();
                            w.add(new InsnNode(DUP2));
                            w.add(new MethodInsnNode(INVOKESTATIC, STORE, "moved", "(Ljava/lang/Object;Ljava/lang/Object;)V", false));
                            m.instructions.insertBefore(p, w);
                            n++;
                        }
                    }
                    if (n == 0) { result[1] = "no write of " + fn.name + " outside constructors"; return null; }
                    ClassWriter cw = new ClassWriter(ClassWriter.COMPUTE_MAXS);
                    cn.accept(cw);
                    result[0] = n + " write(s) of " + name.replace('/', '.') + "." + fn.name;
                    return cw.toByteArray();
                } catch (Throwable e) {
                    result[1] = "barrier rewrite failed: " + e;
                    return null;
                }
            }
        };
        synchronized (TrackPass2.class) {
            String done = barriers.get(key(d.getClassLoader(), dn));
            if (done == null) {
                inst.addTransformer(t, true);
                try {
                    inst.retransformClasses(d);
                } finally {
                    inst.removeTransformer(t);
                }
                if (result[0] == null) throw new Exception(result[1] != null ? result[1] : "the retransform did not reach " + dn);
                barriers.put(key(d.getClassLoader(), dn), result[0]);
            }
        }
        return new String[] {getOwner != null ? dn : null, gName, barriers.get(key(d.getClassLoader(), dn))};
    }

    private static boolean hasField(ClassNode c, String name) {
        for (FieldNode f : c.fields) if (f.name.equals(name)) return true;
        return false;
    }
}
