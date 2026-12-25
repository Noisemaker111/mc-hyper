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
     * The tracker class as it is defined: every store of the watcher-set field goes through TrackStore.wrapSeen. Only when nothing
     * outside the class can store another set there (the field is private, or final: the JVM lets only the declaring class's
     * constructors store a final field) and it is interface-typed (the wrapper is assignable). Null = unchanged.
     */
    public static byte[] wrapSeen(ClassLoader loader, String name, byte[] bytes) {
        TrackShape.Spec s = specs.get(name);
        if (s == null || s.p2fail != null || inst == null) return null;
        ClassNode cn = new ClassNode();
        new ClassReader(bytes).accept(cn, 0);
        FieldNode fn = null;
        for (FieldNode f : cn.fields) if (f.name.equals(s.seenField) && f.desc.equals(s.seenFieldDesc)) fn = f;
        if (fn == null || (fn.access & (ACC_PRIVATE | ACC_FINAL)) == 0 || (fn.access & ACC_STATIC) != 0) { s.p2fail = "the watcher-set field is neither private nor final, so code outside its class may store another set"; return null; }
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
                    if (fn == null || (fn.access & ACC_STATIC) != 0) {
                        result[1] = "the position field " + field + " is not an instance field of " + name;
                        return null;
                    }
                    if ((fn.access & ACC_PRIVATE) == 0) {
                        // a mod made it non-private (ATM10: an access transformer): exact only while no other class writes it
                        String fw = Writes.foreignWriters(name, fn.name);
                        if (fw != null) {
                            result[1] = "the position field " + field + " is not private and " + fw;
                            return null;
                        }
                        Writes.watch(name, fn.name);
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

    /**
     * The position type's coordinates are not final as defined (a mod accessor stripped final), so a position object can change
     * in place. Pass 2 stays exact only if every such write is seen: no class other than the position class writes them (the
     * write index, built as every class loaded, says so; a later one stops the store as it is defined), and the position class's
     * own writes outside constructors call TrackStore.inPlace() first (all stored positions are re-read before the next sweep,
     * and a sweep running now goes stock). A constructor's {@code aload_0; dload; putfield} stores into the object being built
     * (no tracker holds it yet) and is left alone; any other constructor store is barriered too. Returns what it hooked.
     */
    public static String inPlace(TrackShape.Spec s, final Class<?> posClass) throws Exception {
        final String p = s.fxOwner;
        for (String f : new String[] {s.fx, s.fz}) {
            String w = Writes.foreignWriters(p, f);
            if (w != null) throw new Exception(w);
        }
        if (inst == null || !inst.isRetransformClassesSupported()) throw new Exception("the JVM cannot retransform classes");
        if (!mchyper.bridge.Bridge.visibleFrom(posClass.getClassLoader())) throw new Exception(posClass.getName() + "'s loader does not resolve the bridge classes to the agent's");
        Writes.watch(p, s.fx, s.fz);
        final Set<String> fields = new HashSet<String>(Arrays.asList(s.fx, s.fz));
        final String[] result = new String[2];
        synchronized (TrackPass2.class) {
            String done = barriers.get(key(posClass.getClassLoader(), p));
            if (done != null) return done;
            ClassFileTransformer t = new ClassFileTransformer() {
                @Override public byte[] transform(ClassLoader loader, String name, Class<?> redefined, ProtectionDomain pd, byte[] bytes) {
                    if (redefined != posClass) return null;
                    try {
                        ClassNode cn = new ClassNode();
                        new ClassReader(bytes).accept(cn, 0);
                        int[] n = inPlaceCalls(cn, p, fields);
                        result[0] = n[0] + " in-place write(s) of " + p.replace('/', '.') + "." + s0(fields) + " barriered (" + n[1] + " constructor store(s) into the new object left alone)";
                        if (n[0] == 0) return null;
                        ClassWriter cw = new ClassWriter(ClassWriter.COMPUTE_MAXS);
                        cn.accept(cw);
                        return cw.toByteArray();
                    } catch (Throwable e) {
                        result[1] = "in-place barrier rewrite failed: " + e;
                        return null;
                    }
                }
            };
            inst.addTransformer(t, true);
            try {
                inst.retransformClasses(posClass);
            } finally {
                inst.removeTransformer(t);
            }
            if (result[0] == null) throw new Exception(result[1] != null ? result[1] : "the retransform did not reach " + p);
            barriers.put(key(posClass.getClassLoader(), p), result[0]);
        }
        return result[0];
    }

    /** Puts the in-place call before every write of the fields but a constructor's into its own object; {calls put in, stores left alone}. */
    static int[] inPlaceCalls(ClassNode cn, String owner, Set<String> fields) {
        int n = 0, kept = 0;
        for (MethodNode m : cn.methods) {
            boolean ctor = m.name.equals("<init>") && !storesThis(m);
            for (AbstractInsnNode q = m.instructions.getFirst(); q != null; q = q.getNext()) {
                if (q.getOpcode() != PUTFIELD) continue;
                FieldInsnNode f = (FieldInsnNode) q;
                if (!f.owner.equals(owner) || !fields.contains(f.name)) continue;
                if (ctor && ownStore(q)) { kept++; continue; }
                m.instructions.insertBefore(q, new MethodInsnNode(INVOKESTATIC, STORE, "inPlace", "()V", false));
                n++;
            }
        }
        return new int[] {n, kept};
    }

    private static String s0(Set<String> f) { return new TreeSet<String>(f).toString(); }

    private static boolean storesThis(MethodNode m) {
        for (AbstractInsnNode q = m.instructions.getFirst(); q != null; q = q.getNext())
            if (q.getOpcode() == ASTORE && ((VarInsnNode) q).var == 0) return true;
        return false;
    }

    /** {@code aload_0; dload k; putfield}: a constructor storing a parameter into the object it builds. */
    private static boolean ownStore(AbstractInsnNode put) {
        AbstractInsnNode v = prev(put), r = prev(v);
        return v != null && v.getOpcode() == DLOAD && r != null && r.getOpcode() == ALOAD && ((VarInsnNode) r).var == 0;
    }

    private static AbstractInsnNode prev(AbstractInsnNode p) {
        p = p == null ? null : p.getPrevious();
        while (p != null && p.getOpcode() < 0) p = p.getPrevious();
        return p;
    }

    /** The arm-time barrier and wrapper checks, run on a jar offline (track CLI): what pass 2 would hook, or why it would not. */
    public static String offline(Sym.Classes classes, TrackShape.Spec s) {
        if (s.p2fail != null) return "no (" + s.p2fail + ")";
        ClassNode t = classes.get(s.t);
        FieldNode seen = null;
        if (t != null) for (FieldNode f : t.fields) if (f.name.equals(s.seenField) && f.desc.equals(s.seenFieldDesc)) seen = f;
        if (seen == null || (seen.access & (ACC_PRIVATE | ACC_FINAL)) == 0 || (seen.access & ACC_STATIC) != 0) return "no (the watcher-set field is neither private nor final)";
        String field = s.pos.k == Sym.Val.K.FIELD ? s.pos.name : null, desc = null;
        ClassNode d = null;
        for (String n = s.pos.owner; n != null; ) {
            ClassNode c = classes.get(n);
            if (c == null) return "no (cannot read " + n + ")";
            if (field == null ? Sym.find(c, s.pos.name, s.pos.desc) != null : hasField(c, field)) { d = c; break; }
            n = c.superName;
        }
        if (d == null) return "no (" + s.pos.name + " not declared on " + s.pos.owner + " or above)";
        if (field == null) {
            FieldInsnNode g = trivialGetter(d, s.pos.name, s.pos.desc);
            if (g == null) return "no (the position getter " + d.name + "." + s.pos.name + " is not a plain field read)";
            field = g.name;
            desc = g.desc;
        }
        FieldNode fn = null;
        for (FieldNode f : d.fields) if (f.name.equals(field) && (desc == null || f.desc.equals(desc))) fn = f;
        if (fn == null || (fn.access & ACC_STATIC) != 0) return "no (the position field " + field + " is not an instance field)";
        String open = (fn.access & ACC_PRIVATE) == 0 ? " (position field not private: at run time pass 2 needs the write index to show no other writer)" : "";
        int n = 0;
        for (MethodNode m : d.methods) {
            if (m.name.equals("<init>")) continue;
            for (AbstractInsnNode p = m.instructions.getFirst(); p != null; p = p.getNext())
                if (p.getOpcode() == PUTFIELD && ((FieldInsnNode) p).owner.equals(d.name) && ((FieldInsnNode) p).name.equals(fn.name)) n++;
        }
        if (n == 0) return "no (no write of " + fn.name + " outside constructors)";
        return "yes: barrier on " + n + " write(s) of " + d.name.replace('/', '.') + "." + fn.name + " (via " + s.pos + "), watcher set " + s.t.replace('/', '.') + "." + s.seenField + " wrapped" + open;
    }

    private static boolean hasField(ClassNode c, String name) {
        for (FieldNode f : c.fields) if (f.name.equals(name)) return true;
        return false;
    }
}
