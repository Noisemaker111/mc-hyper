// Family "world-io-nbt.streams": the game's own NBT reader and writer, unchanged, run over memory instead of a chain of java.io streams.
package mchyper.patch;

import java.util.*;
import org.objectweb.asm.*;

/**
 * The class is recognised by shape: it opens gzip streams both ways, its static methods take a DataInput or end in a
 * DataOutput, and it writes and reads tag bytes. Each such public method is renamed and called from a wrapper that hands it
 * bridge/NbtStreams' reader or writer, which keep the interface's contract; the body is not touched, so mods' changes to it
 * stay. A body that asks what stream class it got (instanceof, checkcast) could tell them apart and keeps the class stock.
 */
public final class NbtPatch extends FamilyPatch {
    private static final String BRIDGE = "mchyper/bridge/NbtStreams", IN = "java/io/DataInput", OUT = "java/io/DataOutput", RENAMED = "mchyper$";

    private static final Set<String> STREAMS = new HashSet<String>(Arrays.asList("java/io/DataInputStream", "java/io/DataOutputStream", "java/io/InputStream",
        "java/io/OutputStream", "java/io/FilterInputStream", "java/io/FilterOutputStream", "java/io/Closeable", "java/io/Flushable"));

    @Override public String id() { return "world-io-nbt.streams"; }

    @Override public long needs() { return mchyper.bridge.Classes.ZIP; }

    @Override public boolean wants(String internalName, byte[] bytes) {
        return contains(bytes, "java/util/zip/GZIPOutputStream") && contains(bytes, "java/util/zip/GZIPInputStream") && contains(bytes, "(Ljava/io/DataInput;");
    }

    static boolean contains(byte[] b, String text) {
        next:
        for (int i = 0; i <= b.length - text.length(); i++) {
            for (int j = 0; j < text.length(); j++) if (b[i + j] != (byte) text.charAt(j)) continue next;
            return true;
        }
        return false;
    }

    private static final class Target {
        final String name, desc;
        final int slot;
        final boolean reads;
        final String[] throwing;
        final int access;
        Target(int access, String name, String desc, int slot, boolean reads, String[] throwing) {
            this.access = access; this.name = name; this.desc = desc; this.slot = slot; this.reads = reads; this.throwing = throwing;
        }
    }

    /** The argument to swap: a public static method that reads a root from a DataInput first, or writes one to a DataOutput last. */
    private static Target target(int access, String name, String desc, String[] throwing) {
        if ((access & (Opcodes.ACC_PUBLIC | Opcodes.ACC_STATIC)) != (Opcodes.ACC_PUBLIC | Opcodes.ACC_STATIC) || name.startsWith(RENAMED)) return null;
        Type[] args = Type.getArgumentTypes(desc);
        if (args.length < 2) return null;
        if (args[0].getDescriptor().equals("L" + IN + ";")) return new Target(access, name, desc, 0, true, throwing);
        if (args.length == 2 && args[0].getSort() == Type.OBJECT && args[1].getDescriptor().equals("L" + OUT + ";") && Type.getReturnType(desc) == Type.VOID_TYPE)
            return new Target(access, name, desc, args[0].getSize(), false, throwing);
        return null;
    }

    @Override public ZipSwap.Result apply(ClassLoader loader, final String owner, byte[] in) {
        final Map<String, Target> targets = new LinkedHashMap<String, Target>();
        final Set<String> calls = new HashSet<String>();
        final String[] asks = new String[1];
        ClassReader r = new ClassReader(in);
        r.accept(new ClassVisitor(Opcodes.ASM9) {
            @Override public MethodVisitor visitMethod(int a, String n, String d, String s, String[] e) {
                Target t = target(a, n, d, e);
                if (t != null) targets.put(n + d, t);
                return new MethodVisitor(Opcodes.ASM9) {
                    @Override public void visitMethodInsn(int op, String o, String name, String desc, boolean itf) {
                        if (o.equals(IN) || o.equals(OUT)) calls.add(name);
                    }
                    @Override public void visitTypeInsn(int op, String type) {
                        if ((op == Opcodes.INSTANCEOF || op == Opcodes.CHECKCAST) && STREAMS.contains(type)) asks[0] = type;
                    }
                };
            }
        }, ClassReader.SKIP_FRAMES | ClassReader.SKIP_DEBUG);
        int reads = 0, writes = 0;
        for (Target t : targets.values()) if (t.reads) reads++; else writes++;
        if (reads == 0 || writes == 0 || !calls.contains("readByte") || !calls.contains("writeByte"))
            return new ZipSwap.Result(null, "not an NBT reader and writer: " + reads + " read and " + writes + " write entry points");
        if (asks[0] != null) return new ZipSwap.Result(null, "it tests for " + asks[0].replace('/', '.') + ", which memory is not");

        ClassWriter w = new ClassWriter(r, 0);
        final ClassVisitor out = w;
        r.accept(new ClassVisitor(Opcodes.ASM9, w) {
            @Override public MethodVisitor visitMethod(int a, String n, String d, String s, String[] e) {
                if (!targets.containsKey(n + d)) return super.visitMethod(a, n, d, s, e);
                return super.visitMethod(a & ~Opcodes.ACC_PUBLIC | Opcodes.ACC_PRIVATE | Opcodes.ACC_SYNTHETIC, RENAMED + n, d, s, e);
            }
            @Override public void visitEnd() {
                for (Target t : targets.values()) wrap(out, owner, t);
                super.visitEnd();
            }
        }, 0);
        return new ZipSwap.Result(w.toByteArray(), "memory streams for " + reads + " read and " + writes + " write entry points; shadow-verified at run time");
    }

    /** {@code x = in(arg); try { return mchyper$name(.. x ..); } finally { inDone(arg, x); }} */
    private static void wrap(ClassVisitor cv, String owner, Target t) {
        MethodVisitor m = cv.visitMethod(t.access, t.name, t.desc, null, t.throwing);
        Type[] args = Type.getArgumentTypes(t.desc);
        Type result = Type.getReturnType(t.desc);
        String stream = t.reads ? IN : OUT, open = t.reads ? "in" : "out", close = open + "Done";
        List<Object> locals = new ArrayList<Object>();
        int size = 0;
        for (Type a : args) {
            locals.add(a.getSort() == Type.OBJECT ? a.getInternalName() : a.getSort() == Type.ARRAY ? a.getDescriptor() : a.getSort() == Type.LONG ? Opcodes.LONG
                : a.getSort() == Type.DOUBLE ? Opcodes.DOUBLE : a.getSort() == Type.FLOAT ? Opcodes.FLOAT : (Object) Opcodes.INTEGER);
            size += a.getSize();
        }
        locals.add(stream);
        Label from = new Label(), to = new Label(), failed = new Label();
        m.visitCode();
        m.visitTryCatchBlock(from, to, failed, null);
        m.visitVarInsn(Opcodes.ALOAD, t.slot);
        m.visitMethodInsn(Opcodes.INVOKESTATIC, BRIDGE, open, "(L" + stream + ";)L" + stream + ";", false);
        m.visitVarInsn(Opcodes.ASTORE, size);
        m.visitLabel(from);
        int slot = 0;
        for (Type a : args) {
            m.visitVarInsn(a.getOpcode(Opcodes.ILOAD), slot == t.slot ? size : slot);
            slot += a.getSize();
        }
        m.visitMethodInsn(Opcodes.INVOKESTATIC, owner, RENAMED + t.name, t.desc, false);
        m.visitLabel(to);
        done(m, stream, close, t.slot, size);
        m.visitInsn(result.getOpcode(Opcodes.IRETURN));
        m.visitLabel(failed);
        m.visitFrame(Opcodes.F_FULL, locals.size(), locals.toArray(), 1, new Object[] {"java/lang/Throwable"});
        done(m, stream, close, t.slot, size);
        m.visitInsn(Opcodes.ATHROW);
        m.visitMaxs(size + 4, size + 1);
        m.visitEnd();
    }

    private static void done(MethodVisitor m, String stream, String name, int real, int used) {
        m.visitVarInsn(Opcodes.ALOAD, real);
        m.visitVarInsn(Opcodes.ALOAD, used);
        m.visitMethodInsn(Opcodes.INVOKESTATIC, BRIDGE, name, "(L" + stream + ";L" + stream + ";)V", false);
    }
}
