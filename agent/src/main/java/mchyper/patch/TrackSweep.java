// Finds per-player tracking sweeps by shape (for-each over a collection calling Tracker.update(player) with a loop-invariant parameter, where TrackShape proves the update), and rewrites them to Track.begin/update.
package mchyper.patch;

import java.io.InputStream;
import java.io.ByteArrayOutputStream;
import java.lang.reflect.Array;
import java.lang.reflect.Method;
import java.util.*;
import java.util.concurrent.ConcurrentHashMap;
import mchyper.bridge.Track;
import mchyper.bridge.TrackOps;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class TrackSweep implements Opcodes {
    static final String TRACK = "mchyper/bridge/Track";

    private TrackSweep() {}

    // ---- bytes of tracker classes as the JVM defined them (after every other transformer and mixin) ----
    private static final Set<String> wanted = Collections.newSetFromMap(new ConcurrentHashMap<String, Boolean>());
    private static final Map<ClassLoader, Map<String, byte[]>> captured = Collections.synchronizedMap(new WeakHashMap<ClassLoader, Map<String, byte[]>>());

    public static boolean wanted(String name) { return !wanted.isEmpty() && wanted.contains(name); }

    public static void capture(ClassLoader loader, String name, byte[] bytes) {
        synchronized (captured) {
            Map<String, byte[]> m = captured.get(loader);
            if (m == null) captured.put(loader, m = new HashMap<String, byte[]>());
            m.put(name, bytes.clone());
        }
    }

    /**
     * Called as a tracker class is defined, with the bytes the JVM gets (after every other transformer and mixin). The sweep
     * was rewritten when its own class loaded, and the proof then may have read the tracker from its jar, before a loader
     * patched it. The proof reruns here on the defined bytes and decides: null = proved (the spec pass 2 uses is replaced by
     * this one), else why every sweep over this tracker stays stock.
     */
    public static String reprove(ClassLoader loader, String name) {
        Sym.Classes c = classes(loader);
        TrackShape.Spec first = null;
        for (int i = 0; i < Track.sites(); i++) {
            Track.Site s = Track.site(i);
            if (!s.t.equals(name)) continue;
            try {
                TrackShape.Spec spec = TrackShape.analyze(c, s.t, s.u, s.udesc);
                if (first == null) first = spec;
            } catch (Sym.Fail e) {
                String why = name.replace('/', '.') + "." + s.u + " as defined (after other transformers and mixins): " + e.getMessage();
                Track.refuse(name, why);
                TrackPass2.specs.remove(name);
                return why;
            }
        }
        if (first != null) TrackPass2.specs.put(name, first);
        return null;
    }

    /**
     * The tracker's bytes as the agent hands them to the JVM, after {@link #reprove} accepted them: in residual mode the
     * residual copy of the update is added (TrackShape.addFar), and for pass 2 the watcher set is wrapped (TrackPass2.wrapSeen).
     * Null = unchanged. A residual spec whose copy cannot be added sends every sweep over the tracker to stock.
     */
    public static byte[] defined(ClassLoader loader, String name, byte[] bytes) {
        byte[] b = bytes;
        TrackShape.Spec s = TrackPass2.specs.get(name);
        if (s != null && s.residual) {
            ClassNode cn = new ClassNode();
            new ClassReader(b).accept(cn, 0);
            if (!TrackShape.addFar(cn, s)) {
                Track.refuse(name, name.replace('/', '.') + "." + s.u + ": the residual copy could not be added to the bytes that were proved");
                TrackPass2.specs.remove(name);
                return null;
            }
            ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
            cn.accept(w);
            b = w.toByteArray();
        }
        byte[] wrapped = TrackPass2.wrapSeen(loader, name, b);
        if (wrapped != null) b = wrapped;
        return b == bytes ? null : b;
    }

    static byte[] captured(ClassLoader loader, String name) {
        synchronized (captured) {
            Map<String, byte[]> m = captured.get(loader);
            return m == null ? null : m.get(name);
        }
    }

    /** Class bytes for analysis: what the JVM defined when we saw it, else the loader's resource (before other transformers). */
    public static Sym.Classes classes(final ClassLoader loader) {
        return new Sym.Classes() {
            final Map<String, ClassNode> cache = new HashMap<String, ClassNode>();
            @Override public ClassNode get(String name) {
                if (cache.containsKey(name)) return cache.get(name);
                ClassNode cn = null;
                try {
                    byte[] b = captured(loader, name);
                    if (b == null) b = resource(loader, name);
                    if (b != null) {
                        cn = new ClassNode();
                        new ClassReader(b).accept(cn, ClassReader.SKIP_FRAMES | ClassReader.SKIP_DEBUG);
                    }
                } catch (Throwable t) {
                    cn = null;
                }
                cache.put(name, cn);
                return cn;
            }
        };
    }

    static byte[] resource(ClassLoader loader, String name) throws Exception {
        InputStream in = loader != null ? loader.getResourceAsStream(name + ".class") : ClassLoader.getSystemResourceAsStream(name + ".class");
        if (in == null) return null;
        try {
            ByteArrayOutputStream o = new ByteArrayOutputStream();
            byte[] buf = new byte[16384];
            for (int n; (n = in.read(buf)) > 0; ) o.write(buf, 0, n);
            return o.toByteArray();
        } finally {
            in.close();
        }
    }

    // ---- finding sweeps ----

    public static final class Loop {
        MethodNode method;
        MethodInsnNode iterator, call;
        int param;
        public String tracker, update, desc, summary;
        TrackShape.Spec spec;
        String owner;
        /** The tracker was not defined yet, so the proof read its jar bytes; it reruns on the defined bytes (reprove). */
        public boolean provisional;
        public String where() { return owner.replace('/', '.') + "." + method.name + " over " + tracker.replace('/', '.') + "." + update; }
    }

    public static final class Found {
        ClassNode cn;
        public final List<Loop> loops = new ArrayList<Loop>();
        public final List<String> rejected = new ArrayList<String>();
    }

    /** Cheap byte check before parsing: a for-each loop needs Iterator.hasNext in the constant pool. */
    public static boolean prefilter(byte[] b) {
        byte[] k = {'h', 'a', 's', 'N', 'e', 'x', 't'};
        outer:
        for (int i = 0; i + k.length <= b.length; i++) {
            for (int j = 0; j < k.length; j++) if (b[i + j] != k[j]) continue outer;
            return true;
        }
        return false;
    }

    private static final Map<String, Object> verdicts = new ConcurrentHashMap<String, Object>();

    public static Found find(byte[] bytes, ClassLoader loader, Sym.Classes classes) {
        ClassNode cn = new ClassNode();
        new ClassReader(bytes).accept(cn, 0);
        Found f = new Found();
        f.cn = cn;
        for (MethodNode m : cn.methods) {
            if (m.instructions.size() == 0) continue;
            for (AbstractInsnNode p = m.instructions.getFirst(); p != null; p = p.getNext()) {
                if (!(p instanceof MethodInsnNode)) continue;
                MethodInsnNode it = (MethodInsnNode) p;
                if (!it.name.equals("iterator") || !it.desc.startsWith("()L")) continue;
                Loop l = loop(m, it);
                if (l == null) continue;
                String key = System.identityHashCode(loader) + ":" + l.tracker + "." + l.update + l.desc;
                Object v = verdicts.get(key);
                if (v == null) {
                    try {
                        v = TrackShape.analyze(classes, l.tracker, l.update, l.desc);
                    } catch (Sym.Fail e) {
                        v = hasCompare(classes.get(l.tracker), l.update, l.desc) ? l.tracker.replace('/', '.') + "." + l.update + ": " + e.getMessage() : "";
                    }
                    verdicts.put(key, v);
                }
                l.owner = cn.name;
                l.provisional = captured(loader, l.tracker) == null;
                if (v instanceof TrackShape.Spec) {
                    l.summary = ((TrackShape.Spec) v).summary;
                    l.spec = (TrackShape.Spec) v;
                    f.loops.add(l);
                } else if (!((String) v).isEmpty()) f.rejected.add(cn.name.replace('/', '.') + "." + m.name + " over " + v);
            }
        }
        return f;
    }

    private static boolean hasCompare(ClassNode c, String name, String desc) {
        MethodNode m = Sym.find(c, name, desc);
        if (m == null) return false;
        for (AbstractInsnNode p = m.instructions.getFirst(); p != null; p = p.getNext()) if (p.getOpcode() == DCMPG || p.getOpcode() == DCMPL) return true;
        return false;
    }

    /**
     * javac's for-each: {@code coll.iterator(); astore it; L: aload it; hasNext; ifeq END; aload it; next; checkcast T; astore e;
     * body; goto L; END}. The body must contain exactly one {@code e.m(param)V} on T, where param is a method parameter that is
     * never reassigned and neither e nor it is stored to in the body.
     */
    static Loop loop(MethodNode m, MethodInsnNode iter) {
        AbstractInsnNode p = Sym.real(iter.getNext());
        if (p == null || p.getOpcode() != ASTORE) return null;
        int it = ((VarInsnNode) p).var;
        p = SweepPatch.skip(p);
        LabelNode top = null;
        for (AbstractInsnNode q = p.getNext(); q != null && q.getOpcode() < 0; q = q.getNext()) if (q instanceof LabelNode) top = (LabelNode) q;
        p = Sym.real(p.getNext());
        if (top == null || !load(p, it)) return null;
        p = Sym.real(p.getNext());
        if (!(p instanceof MethodInsnNode) || !((MethodInsnNode) p).name.equals("hasNext") || !((MethodInsnNode) p).desc.equals("()Z")) return null;
        p = Sym.real(p.getNext());
        if (p == null || p.getOpcode() != IFEQ) return null;
        LabelNode end = ((JumpInsnNode) p).label;
        p = Sym.real(p.getNext());
        if (!load(p, it)) return null;
        p = Sym.real(p.getNext());
        if (!(p instanceof MethodInsnNode) || !((MethodInsnNode) p).name.equals("next") || !((MethodInsnNode) p).desc.equals("()Ljava/lang/Object;")) return null;
        p = Sym.real(p.getNext());
        if (p == null || p.getOpcode() != CHECKCAST) return null;
        String t = ((TypeInsnNode) p).desc;
        p = Sym.real(p.getNext());
        if (p == null || p.getOpcode() != ASTORE) return null;
        int e = ((VarInsnNode) p).var;
        // body: up to the backward goto to top, which must sit right before END
        AbstractInsnNode back = null;
        for (AbstractInsnNode q = p.getNext(); q != null && q != end; q = q.getNext()) {
            if (q.getOpcode() == GOTO && ((JumpInsnNode) q).label == top) back = q;
        }
        if (back == null || Sym.real(back.getNext()) != Sym.real(end)) return null;
        Set<Integer> params = paramSlots(m);
        MethodInsnNode call = null;
        int param = -1;
        for (AbstractInsnNode q = p.getNext(); q != back; q = q.getNext()) {
            if (q instanceof VarInsnNode && q.getOpcode() >= ISTORE && q.getOpcode() <= ASTORE && (((VarInsnNode) q).var == e || ((VarInsnNode) q).var == it)) return null;
            if (q.getOpcode() != INVOKEVIRTUAL) continue;
            MethodInsnNode c = (MethodInsnNode) q;
            if (!c.owner.equals(t) || !c.desc.endsWith(")V") || Type.getArgumentTypes(c.desc).length != 1 || Type.getArgumentTypes(c.desc)[0].getSort() != Type.OBJECT) continue;
            AbstractInsnNode a = prevReal(c), r = prevReal(a);
            if (a == null || a.getOpcode() != ALOAD || !params.contains(((VarInsnNode) a).var) || !load(r, e)) continue;
            if (call != null) return null; // two candidate calls in one loop: not the shape
            call = c;
            param = ((VarInsnNode) a).var;
        }
        if (call == null || stored(m, param)) return null;
        Loop l = new Loop();
        l.method = m; l.iterator = iter; l.call = call; l.param = param;
        l.tracker = t; l.update = call.name; l.desc = call.desc;
        return l;
    }

    private static boolean load(AbstractInsnNode p, int var) { return p != null && p.getOpcode() == ALOAD && ((VarInsnNode) p).var == var; }

    private static AbstractInsnNode prevReal(AbstractInsnNode p) {
        p = p == null ? null : p.getPrevious();
        while (p != null && p.getOpcode() < 0) p = p.getPrevious();
        return p;
    }

    private static Set<Integer> paramSlots(MethodNode m) {
        Set<Integer> s = new HashSet<Integer>();
        int slot = (m.access & ACC_STATIC) == 0 ? 1 : 0;
        for (Type t : Type.getArgumentTypes(m.desc)) {
            if (t.getSort() == Type.OBJECT) s.add(slot);
            slot += t.getSize();
        }
        return s;
    }

    private static boolean stored(MethodNode m, int var) {
        for (AbstractInsnNode q = m.instructions.getFirst(); q != null; q = q.getNext())
            if (q instanceof VarInsnNode && q.getOpcode() >= ISTORE && q.getOpcode() <= ASTORE && ((VarInsnNode) q).var == var) return true;
        for (AbstractInsnNode q = m.instructions.getFirst(); q != null; q = q.getNext())
            if (q instanceof IincInsnNode && ((IincInsnNode) q).var == var) return true;
        return false;
    }

    // ---- rewriting ----

    /** Rewrites every found loop: begin(collection, player, site) before iterator(), update(entry, player, site) for the call. */
    public static byte[] rewrite(Found f) {
        String outer = f.cn.name.replace('/', '.');
        for (Loop l : f.loops) {
            int site = Track.register(outer + "." + l.method.name, l.tracker, l.update, l.desc, l.summary);
            wanted.add(l.tracker);
            TrackPass2.specs.put(l.tracker, l.spec);
            InsnList pre = new InsnList();
            pre.add(new InsnNode(DUP));
            pre.add(new VarInsnNode(ALOAD, l.param));
            pre.add(new LdcInsnNode(site));
            pre.add(new MethodInsnNode(INVOKESTATIC, "java/lang/invoke/MethodHandles", "lookup", "()Ljava/lang/invoke/MethodHandles$Lookup;", false));
            pre.add(new MethodInsnNode(INVOKESTATIC, TRACK, "begin", "(Ljava/lang/Object;Ljava/lang/Object;ILjava/lang/Object;)V", false));
            l.method.instructions.insertBefore(l.iterator, pre);
            l.method.instructions.insertBefore(l.call, new LdcInsnNode(site));
            l.method.instructions.set(l.call, new MethodInsnNode(INVOKESTATIC, TRACK, "update", "(Ljava/lang/Object;Ljava/lang/Object;I)V", false));
        }
        // stack effects are unchanged at every branch target (begin consumes what it pushed; update consumes what the call did),
        // so the existing frames stay valid and only max stack is recomputed
        ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
        f.cn.accept(w);
        return w.toByteArray();
    }

    // ---- arming (first sweep with entries, on the game thread) ----

    /** Whether this JVM can define hidden nestmate classes (Java 15+), which the accessors need. */
    public static boolean supported() {
        try {
            Class.forName("java.lang.invoke.MethodHandles$Lookup$ClassOption");
            return true;
        } catch (Throwable t) {
            return false;
        }
    }

    public static final Track.Armer ARMER = new Track.Armer() {
        @Override public String arm2(Track.Site s, Object first, Object player) throws Exception { return TrackSweep.arm2(s, first, player); }

        private final Map<Integer, TrackOps> ahead = new ConcurrentHashMap<Integer, TrackOps>();

        @Override public void prepare(Track.Site s, Class<?> tracker, Object lookup, Object first) throws Exception {
            TrackOps ops = arm(s, tracker, lookup, false);
            ahead.put(s.id, ops);
        }

        @Override public void hooks(Track.Site s, Class<?> tracker, Object first) throws Exception {
            TrackShape.Spec spec = armed.get(s.id);
            Object entity = s.ops().entity(first);
            if (!Track.pass2 || spec.p2fail != null || entity == null || TrackPass2.inst == null) return;
            barriers(spec, tracker.getClassLoader(), entity.getClass());
        }

        @Override public TrackOps arm(Track.Site s, Class<?> tracker, Object lookup, boolean forwardOnly) throws Exception {
            TrackOps done = forwardOnly ? null : ahead.remove(s.id);
            if (done != null) return done;
            TrackShape.Spec spec = null;
            if (!forwardOnly) {
                byte[] b = captured(tracker.getClassLoader(), s.t);
                if (b == null) throw new Exception(s.t + " was defined before its sweep was patched, so its final bytes were not seen");
                spec = TrackShape.analyze(classes(tracker.getClassLoader()), s.t, s.u, s.udesc);
                if (spec.residual && !declares(tracker, TrackShape.FAR))
                    throw new Exception(s.t + " needs the residual copy " + TrackShape.FAR + " but was defined without it");
                Track.detail(s, spec.summary);
                armed.put(s.id, spec);
            }
            if (!(lookup instanceof java.lang.invoke.MethodHandles.Lookup)) throw new Exception("no lookup from the sweep class");
            java.lang.invoke.MethodHandles.Lookup in = (java.lang.invoke.MethodHandles.Lookup) lookup;
            String host = in.lookupClass().getName().replace('.', '/');
            byte[] ops = TrackShape.generate(s.t, s.u, s.udesc, spec, host.substring(0, host.lastIndexOf('/') + 1) + "MchyperTrackOps");
            try {
                return (TrackOps) defineHidden(in, ops);
            } catch (Exception e) {
                throw e;
            } catch (Throwable e) {
                throw new Exception("defining the accessors failed: " + e, e);
            }
        }
    };

    static final Map<Integer, TrackShape.Spec> armed = new ConcurrentHashMap<Integer, TrackShape.Spec>();
    private static Track.Site storeSite;

    /** Test hook: forget which site owns the store, and clear the store. */
    public static synchronized void testResetStore() {
        storeSite = null;
        mchyper.bridge.TrackStore.testReset();
    }

    static String arm2(Track.Site s, Object first, Object player) throws Exception {
        TrackShape.Spec spec = armed.get(s.id);
        if (spec == null) throw new Exception("not armed");
        if (spec.p2fail != null) throw new Exception(spec.p2fail);
        if (TrackPass2.inst == null) throw new Exception("no Instrumentation");
        TrackShape.Spec loadSpec = TrackPass2.specs.get(s.t);
        if (loadSpec != null && loadSpec.p2fail != null) throw new Exception(loadSpec.p2fail);
        if (!TrackPass2.wrappedIn(s.tracker().getClassLoader(), s.t)) throw new Exception("the tracker's watcher sets are not wrapped (" + s.t + " was not seen loading after its sweep)");
        synchronized (TrackSweep.class) {
            if (storeSite != null) {
                if (storeSite.tracker() != s.tracker()) throw new Exception("pass 2 already serves another tracker class");
                return "shares the store of " + storeSite.outer;
            }
            // every accessor the store, the barrier and update() use links and runs here, before anything depends on it
            mchyper.bridge.TrackOps ops = s.ops();
            Object ent = ops.entity(first);
            if (ent == null) throw new Exception("first entry has no entity");
            ops.seenSet(first);
            ops.seenKey(player);
            ops.seen(first, player);
            Object pos = spec.pos.k == Sym.Val.K.CALL ? ent.getClass().getMethod(spec.pos.name).invoke(ent) : null;
            if (pos != null && (Double.doubleToRawLongBits(ops.vx(pos)) != Double.doubleToRawLongBits(ops.ex(first))
                || Double.doubleToRawLongBits(ops.vz(pos)) != Double.doubleToRawLongBits(ops.ez(first))))
                throw new Exception("the position accessors disagree on the first entry");
            String[] b = barriers(spec, s.tracker().getClassLoader(), ent.getClass());
            String inPlace = b[3];
            boolean ownerFixed = spec.owner == null || finalField(classes(s.tracker().getClassLoader()), spec.owner.owner, spec.owner.name, spec.owner.desc);
            mchyper.bridge.TrackStore.start(s.ops(), Thread.currentThread(), b[0], b[1], ownerFixed);
            if (inPlace != null) {
                // a writer defined while arming, before the store could be stopped by it
                String late = null;
                for (String f : new String[] {spec.fx, spec.fz}) if (late == null) late = Writes.foreignWriters(spec.fxOwner, f);
                if (late != null) { mchyper.bridge.TrackStore.stopFor(late); throw new Exception(late); }
            }
            storeSite = s;
            return "barrier on " + b[2] + (b[1] != null ? " (getter " + b[1] + ")" : "") + (inPlace != null ? "; coordinates not final: " + inPlace : "")
                + "; watcher sets wrapped" + (ownerFixed ? "; owner kept per slot" : "; owner read per pair (not final)");
        }
    }

    /** Puts the write barriers in place, or finds them there: TrackPass2.barrier's answer, then what was hooked in the position class or null. */
    private static String[] barriers(TrackShape.Spec spec, ClassLoader loader, Class<?> entity) throws Exception {
        // the barrier sees writes of the entity's position reference; when the coordinates inside the position object are
        // not final as defined (a mod's accessor strips final), their in-place writes need a barrier of their own
        Class<?> posClass = Class.forName(spec.fxOwner.replace('/', '.'), false, loader);
        String inPlace = null;
        if (!finalField(posClass, spec.fx) || !finalField(posClass, spec.fz)) {
            try {
                inPlace = TrackPass2.inPlace(spec, posClass);
            } catch (Exception e) {
                throw new Exception(spec.fxOwner.replace('/', '.') + "'s coordinates are not final as defined, and their in-place writes cannot all be seen: " + e.getMessage());
            }
        }
        String[] b = Arrays.copyOf(TrackPass2.barrier(spec, entity), 4);
        b[3] = inPlace;
        return b;
    }

    static boolean declares(Class<?> c, String method) {
        for (Method m : c.getDeclaredMethods()) if (m.getName().equals(method)) return true;
        return false;
    }

    /** Whether the instance field of a loaded class (looked up from it through its superclasses, as the JVM resolves it) is final. */
    public static boolean finalField(Class<?> c, String name) {
        for (; c != null; c = c.getSuperclass()) {
            try {
                int m = c.getDeclaredField(name).getModifiers();
                return java.lang.reflect.Modifier.isFinal(m) && !java.lang.reflect.Modifier.isStatic(m);
            } catch (NoSuchFieldException e) {
                // declared higher up
            }
        }
        return false;
    }

    /** Whether the instance field (resolved from owner up its superclasses, as the JVM does) is final; unreadable = no. */
    static boolean finalField(Sym.Classes classes, String owner, String name, String desc) {
        for (String n = owner; n != null; ) {
            ClassNode c = classes.get(n);
            if (c == null) return false;
            for (FieldNode f : c.fields)
                if (f.name.equals(name) && f.desc.equals(desc)) return (f.access & Opcodes.ACC_FINAL) != 0 && (f.access & Opcodes.ACC_STATIC) == 0;
            n = c.superName;
        }
        return false;
    }

    /** Defines bytes as a hidden class in the nest of the lookup class (whose own Lookup, passed by the patched code, has full privilege). */
    static Object defineHidden(java.lang.invoke.MethodHandles.Lookup in, byte[] bytes) throws Throwable {
        @SuppressWarnings({"unchecked", "rawtypes"})
        Class<Enum> opt = (Class<Enum>) Class.forName("java.lang.invoke.MethodHandles$Lookup$ClassOption");
        Object opts = Array.newInstance(opt, 1);
        Array.set(opts, 0, Enum.valueOf(opt, "NESTMATE"));
        Method dh = java.lang.invoke.MethodHandles.Lookup.class.getMethod("defineHiddenClass", byte[].class, boolean.class, opts.getClass());
        java.lang.invoke.MethodHandles.Lookup hidden = (java.lang.invoke.MethodHandles.Lookup) dh.invoke(in, bytes, true, opts);
        return hidden.findConstructor(hidden.lookupClass(), java.lang.invoke.MethodType.methodType(void.class)).invoke();
    }
}
