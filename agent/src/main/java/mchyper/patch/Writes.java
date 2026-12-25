// Index of writes to fields a class does not declare (another class's field, or an inherited one), built as every class is defined, so tracking pass 2 can tell which code can write a field a mod made non-private or non-final.
package mchyper.patch;

import java.util.*;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicLong;
import mchyper.agent.Log;
import org.objectweb.asm.*;

/**
 * For every class the agent sees: its superclass, and the instance fields it writes ({@code putfield}) that it does not
 * declare itself. A class is parsed only when its bytes hold a putfield opcode followed by the constant-pool index of such a
 * field reference (a superset of its real putfields, so nothing is missed). Tracking pass 2 barriers writes of the entity's
 * position field and relies on the position object's coordinates not changing in place; when a mod made the position field
 * non-private (ATM10: an access transformer) or the coordinates non-final (ATM10: Bumblezone's accessor on Vec3), the barrier
 * covers the declaring class's own writes, and any other writer (another class, or a subclass writing the inherited field),
 * known when arming or defined later, keeps or takes pass 2 off. A class that cannot be read leaves the index incomplete,
 * which refuses too.
 */
public final class Writes {
    private Writes() {}

    /** "owner.name" -> classes (internal names) that write it without declaring it. */
    static final Map<String, Set<String>> writers = new ConcurrentHashMap<String, Set<String>>();
    /** Superclass of every class seen (only when not java/lang/Object), to tell a subclass of a watched class by name. */
    static final Map<String, String> supers = new ConcurrentHashMap<String, String>();
    /** Fields pass 2 relies on, by declaring class: a writer of one defined later stops the store before it can run. */
    static final Map<String, Set<String>> watched = new ConcurrentHashMap<String, Set<String>>();
    static volatile String incomplete;
    static volatile boolean on;
    static final AtomicLong seen = new AtomicLong(), read = new AtomicLong();

    /** Called by the agent for every class it is handed (after every loader transform and mixin), before it is defined. */
    public static void observe(String name, byte[] b) { observe(name, b, 0); }

    /** @param facts from {@link mchyper.bridge.Classes#facts}: many classes write no field but their own, and are not read further. */
    public static void observe(String name, byte[] b, long facts) {
        if (!on) return;
        try {
            seen.incrementAndGet();
            ClassReader r = mchyper.bridge.Classes.may(facts, mchyper.bridge.Classes.WRITES) ? new ClassReader(b) : null;
            String sup = r != null ? r.getSuperName() : mchyper.bridge.Classes.superName(facts, b);
            if (sup != null && !sup.equals("java/lang/Object")) {
                supers.put(name, sup);
                if (!watched.isEmpty()) newSubclass(name);
            }
            if (r == null) return;
            final Set<String> declared = declaredFields(r);
            if (!maybeWritesUndeclared(r, b, name, declared)) return;
            read.incrementAndGet();
            final String self = name;
            r.accept(new ClassVisitor(Opcodes.ASM9) {
                @Override public MethodVisitor visitMethod(int access, String mn, String desc, String sig, String[] ex) {
                    return new MethodVisitor(Opcodes.ASM9) {
                        @Override public void visitFieldInsn(int op, String owner, String field, String fdesc) {
                            if (op != Opcodes.PUTFIELD || (owner.equals(self) && declared.contains(field))) return;
                            record(self, owner, field);
                        }
                    };
                }
            }, ClassReader.SKIP_DEBUG | ClassReader.SKIP_FRAMES);
        } catch (Throwable t) {
            if (incomplete == null) incomplete = name.replace('/', '.') + " could not be read (" + t + ")";
        }
    }

    private static void record(String self, String owner, String field) {
        String key = owner + "." + field;
        Set<String> s = writers.get(key);
        if (s == null) {
            writers.putIfAbsent(key, Collections.newSetFromMap(new ConcurrentHashMap<String, Boolean>()));
            s = writers.get(key);
        }
        s.add(self);
        for (Map.Entry<String, Set<String>> w : watched.entrySet())
            if (w.getValue().contains(field) && !self.equals(w.getKey()) && (owner.equals(w.getKey()) || sub(owner, w.getKey())))
                stop(self.replace('/', '.') + " (defined after pass 2 armed) writes " + key.replace('/', '.') + " in place");
    }

    /**
     * A class just defined is a subclass of a watched one: writers recorded earlier against its name (when it was still unknown)
     * write the watched field. A subclass is defined before any instance of it exists, so no such write has run yet.
     */
    private static void newSubclass(String c) {
        for (Map.Entry<String, Set<String>> w : watched.entrySet()) {
            if (!sub(c, w.getKey())) continue;
            for (String f : w.getValue()) {
                Set<String> s = writers.get(c + "." + f);
                if (s != null && !s.isEmpty()) stop(s + " write " + c.replace('/', '.') + "." + f + ", a subclass of " + w.getKey().replace('/', '.') + " defined after pass 2 armed");
            }
        }
    }

    private static void stop(String why) { mchyper.bridge.TrackStore.stopFor(why); mchyper.bridge.Sweeps.refuse(why); }

    /** Whether c is a strict subclass of p by the superclass names seen (one loader's namespace). */
    static boolean sub(String c, String p) {
        String k = supers.get(c);
        for (int i = 0; k != null && i < 64; i++) {
            if (k.equals(p)) return true;
            k = supers.get(k);
        }
        return false;
    }

    /** Names of the fields a class declares (from the class file's fields table). */
    private static Set<String> declaredFields(ClassReader r) {
        char[] buf = new char[Math.max(r.getMaxStringLength(), 16)];
        int off = r.header + 6;
        off += 2 + 2 * r.readUnsignedShort(off); // interfaces
        int n = r.readUnsignedShort(off);
        off += 2;
        Set<String> s = new HashSet<String>();
        for (int i = 0; i < n; i++) {
            s.add(r.readUTF8(off + 2, buf));
            int attrs = r.readUnsignedShort(off + 6);
            off += 8;
            for (int a = 0; a < attrs; a++) off += 6 + r.readInt(off + 2);
        }
        return s;
    }

    /**
     * Whether the class may write a field it does not declare: the constant-pool indexes of such field references, then any
     * putfield opcode byte (0xb5) after the constant pool followed by one of them. Every real putfield of one matches.
     */
    private static boolean maybeWritesUndeclared(ClassReader r, byte[] b, String self, Set<String> declared) {
        char[] buf = new char[Math.max(r.getMaxStringLength(), 16)];
        int n = r.getItemCount();
        boolean[] idx = new boolean[n];
        boolean any = false;
        for (int i = 1; i < n; i++) {
            int off = r.getItem(i);
            if (off == 0 || b[off - 1] != 9) continue; // CONSTANT_Fieldref
            int nat = r.getItem(r.readUnsignedShort(off + 2));
            if (!self.equals(r.readClass(off, buf)) || !declared.contains(r.readUTF8(nat, buf))) { idx[i] = true; any = true; }
        }
        if (!any) return false;
        for (int p = r.header; p + 2 < b.length; p++) {
            if ((b[p] & 0xff) != 0xb5) continue;
            int i = ((b[p + 1] & 0xff) << 8) | (b[p + 2] & 0xff);
            if (i < n && idx[i]) return true;
        }
        return false;
    }

    /**
     * Classes other than owner that write owner.field (as owner's field or as an inherited field of a subclass), or why that
     * is unknown; null = none.
     */
    static String foreignWriters(String owner, String field) {
        if (!on) return "the write index was off from startup";
        if (incomplete != null) return "the write index is incomplete: " + incomplete;
        Set<String> names = new TreeSet<String>();
        for (Map.Entry<String, Set<String>> e : writers.entrySet()) {
            String k = e.getKey();
            int dot = k.lastIndexOf('.');
            if (!k.substring(dot + 1).equals(field)) continue;
            String o = k.substring(0, dot);
            if (!o.equals(owner) && !sub(o, owner)) continue;
            for (String c : e.getValue()) if (!c.equals(owner)) names.add(c.replace('/', '.') + (o.equals(owner) ? "" : " (as " + o.replace('/', '.') + ")"));
        }
        return names.isEmpty() ? null : names + " write " + owner.replace('/', '.') + "." + field;
    }

    /** From now on a class defined with a write of one of these fields of owner (or a subclass) stops the pass-2 store. */
    static void watch(String owner, String... fields) {
        Set<String> s = Collections.newSetFromMap(new ConcurrentHashMap<String, Boolean>());
        Set<String> old = watched.get(owner);
        if (old != null) s.addAll(old);
        s.addAll(Arrays.asList(fields));
        watched.put(owner, s);
    }

    public static void start() {
        on = true;
        Log.info("tracking pass 2: indexing writes of undeclared fields as classes load");
    }

    /** Test hook. */
    public static void testReset() {
        writers.clear();
        supers.clear();
        watched.clear();
        incomplete = null;
    }

    public static String report() {
        return seen.get() + " classes seen, " + read.get() + " read for writes, " + writers.size() + " fields written by classes that do not declare them"
            + (incomplete != null ? "; incomplete: " + incomplete : "");
    }
}
