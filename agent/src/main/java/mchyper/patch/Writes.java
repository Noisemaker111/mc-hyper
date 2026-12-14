// Index of in-place writes to double fields a class does not declare, built as every class is defined, so tracking pass 2 can tell which code can change a position object's coordinates once a mod made them non-final.
package mchyper.patch;

import java.util.*;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicLong;
import mchyper.agent.Log;
import org.objectweb.asm.*;

/**
 * For every class the agent sees: its superclass, and the double instance fields it writes ({@code putfield}, descriptor D)
 * that it does not declare itself (another class's field, or one it inherits). Only a class whose constant pool holds such a
 * field reference has its code read. Tracking pass 2 keeps entity x/z in arrays; when the position type's coordinates are not
 * final as defined (ATM10: Bumblezone's accessor strips final from Vec3's), writes inside the position class are barriered,
 * and any other writer of them (the position class's own fields, or a subclass's inherited ones), now or defined later, keeps
 * or takes pass 2 off. A class that cannot be read leaves the index incomplete, which refuses too.
 */
public final class Writes {
    private Writes() {}

    /** "owner.name" -> classes (internal names) that write it without declaring it. */
    static final Map<String, Set<String>> writers = new ConcurrentHashMap<String, Set<String>>();
    /** Superclass of every class seen (only when not java/lang/Object), to tell a subclass of the position type by name. */
    static final Map<String, String> supers = new ConcurrentHashMap<String, String>();
    /** Set when pass 2 armed on non-final coordinates: owner and coordinate field names; a later writer stops the store. */
    static volatile String watchOwner;
    static volatile Set<String> watchFields = Collections.emptySet();
    static volatile String incomplete;
    static volatile boolean on;
    static final AtomicLong seen = new AtomicLong(), read = new AtomicLong();

    /** Called by the agent for every class it is handed (after every loader transform and mixin), before it is defined. */
    public static void observe(String name, byte[] b) {
        if (!on) return;
        try {
            seen.incrementAndGet();
            ClassReader r = new ClassReader(b);
            String sup = r.getSuperName();
            if (sup != null && !sup.equals("java/lang/Object")) supers.put(name, sup);
            final Set<String> declared = declaredFields(r);
            if (!undeclaredDoubleRef(r, b, name, declared)) return;
            read.incrementAndGet();
            final String self = name;
            r.accept(new ClassVisitor(Opcodes.ASM9) {
                @Override public MethodVisitor visitMethod(int access, String mn, String desc, String sig, String[] ex) {
                    return new MethodVisitor(Opcodes.ASM9) {
                        @Override public void visitFieldInsn(int op, String owner, String field, String fdesc) {
                            if (op != Opcodes.PUTFIELD || !fdesc.equals("D") || (owner.equals(self) && declared.contains(field))) return;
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
        String w = watchOwner;
        if (w != null && watchFields.contains(field) && !self.equals(w) && (owner.equals(w) || sub(owner, w) || unknown(owner)))
            mchyper.bridge.TrackStore.stopFor(self.replace('/', '.') + " (defined after pass 2 armed) writes " + key.replace('/', '.') + " in place");
    }

    /** An owner the index has not seen (not loaded yet, outside the JDK): it might yet turn out a subclass of the position type. */
    private static boolean unknown(String owner) {
        return !supers.containsKey(owner) && !owner.startsWith("java/") && !owner.startsWith("javax/") && !owner.startsWith("jdk/") && !owner.startsWith("sun/");
    }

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

    /** Whether the constant pool holds a field reference with descriptor D to a field this class does not declare. */
    private static boolean undeclaredDoubleRef(ClassReader r, byte[] b, String self, Set<String> declared) {
        char[] buf = new char[Math.max(r.getMaxStringLength(), 16)];
        for (int i = 1; i < r.getItemCount(); i++) {
            int off = r.getItem(i);
            if (off == 0 || b[off - 1] != 9) continue; // CONSTANT_Fieldref
            int nat = r.getItem(r.readUnsignedShort(off + 2));
            if (!"D".equals(r.readUTF8(nat + 2, buf))) continue;
            if (!self.equals(r.readClass(off, buf)) || !declared.contains(r.readUTF8(nat, buf))) return true;
        }
        return false;
    }

    /**
     * Classes other than owner that write owner.field in place (as owner's field or as an inherited field of a subclass), or
     * why that is unknown; null = none.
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
            for (String c : e.getValue()) if (!c.equals(owner)) names.add(c.replace('/', '.') + " (as " + o.replace('/', '.') + ")");
        }
        return names.isEmpty() ? null : names + " write " + owner.replace('/', '.') + "." + field + " in place";
    }

    /** From now on a class defined with a write of these coordinates stops the pass-2 store before it can run. */
    static void watch(String owner, String fx, String fz) {
        watchFields = new HashSet<String>(Arrays.asList(fx, fz));
        watchOwner = owner;
    }

    public static void start() {
        on = true;
        Log.info("tracking pass 2: indexing in-place double-field writes as classes load");
    }

    /** Test hook. */
    public static void testReset() {
        writers.clear();
        supers.clear();
        watchOwner = null;
        watchFields = Collections.emptySet();
        incomplete = null;
    }

    public static String report() {
        return seen.get() + " classes seen, " + read.get() + " read for writes, " + writers.size() + " double fields written by other classes"
            + (incomplete != null ? "; incomplete: " + incomplete : "");
    }
}
