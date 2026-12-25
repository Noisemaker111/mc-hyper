// Patch "stream-swap": in a discovered chunk stream factory, `new InflaterInputStream(in)` and `new DeflaterOutputStream(out)` become the whole-buffer Blood streams (same constructor, subclasses).
package mchyper.patch;

import java.util.*;
import org.objectweb.asm.*;

public final class StreamSwap {
    static final String IN = "java/util/zip/InflaterInputStream", OUT = "java/util/zip/DeflaterOutputStream";
    private static final Map<String, String> SWAP = new HashMap<String, String>();
    static {
        SWAP.put(IN, "mchyper/bridge/HyperInflaterInputStream");
        SWAP.put(OUT, "mchyper/bridge/HyperDeflaterOutputStream");
    }
    /** A method that hands out the stream it wraps. Others may read a stream that never ends (a socket), which reading whole would hang. */
    private static final Set<String> RETURNS = new HashSet<String>(Arrays.asList("Ljava/io/InputStream;", "Ljava/io/DataInputStream;", "Ljava/io/OutputStream;", "Ljava/io/DataOutputStream;"));

    private StreamSwap() {}

    static boolean ctor(String owner, String desc) {
        return IN.equals(owner) && "(Ljava/io/InputStream;)V".equals(desc) || OUT.equals(owner) && "(Ljava/io/OutputStream;)V".equals(desc);
    }

    public static ZipSwap.Result apply(byte[] in) {
        // Pass 1: methods where every such NEW has the plain one-argument constructor.
        final Set<String> methods = new HashSet<String>();
        final int[] sites = new int[1];
        ClassReader r = new ClassReader(in);
        r.accept(new ClassVisitor(Opcodes.ASM9) {
            @Override public MethodVisitor visitMethod(int a, final String n, final String d, String s, String[] e) {
                if (!RETURNS.contains(Type.getReturnType(d).getDescriptor())) return null;
                return new MethodVisitor(Opcodes.ASM9) {
                    int news, inits;
                    @Override public void visitTypeInsn(int op, String type) { if (op == Opcodes.NEW && SWAP.containsKey(type)) news++; }
                    @Override public void visitMethodInsn(int op, String owner, String name, String desc, boolean itf) {
                        if (op == Opcodes.INVOKESPECIAL && "<init>".equals(name) && ctor(owner, desc)) inits++;
                    }
                    @Override public void visitEnd() { if (news > 0 && news == inits) { methods.add(n + d); sites[0] += news; } }
                };
            }
        }, ClassReader.SKIP_FRAMES | ClassReader.SKIP_DEBUG);
        if (methods.isEmpty()) return new ZipSwap.Result(null, "returns no zlib stream it constructs");
        ClassWriter w = new ClassWriter(r, 0);
        r.accept(new ClassVisitor(Opcodes.ASM9, w) {
            @Override public MethodVisitor visitMethod(int a, String n, String d, String s, String[] e) {
                MethodVisitor m = super.visitMethod(a, n, d, s, e);
                if (!methods.contains(n + d)) return m;
                return new MethodVisitor(Opcodes.ASM9, m) {
                    @Override public void visitTypeInsn(int op, String type) {
                        super.visitTypeInsn(op, op == Opcodes.NEW && SWAP.containsKey(type) ? SWAP.get(type) : type);
                    }
                    @Override public void visitMethodInsn(int op, String owner, String name, String desc, boolean itf) {
                        if (op == Opcodes.INVOKESPECIAL && "<init>".equals(name) && ctor(owner, desc)) owner = SWAP.get(owner);
                        super.visitMethodInsn(op, owner, name, desc, itf);
                    }
                };
            }
        }, 0);
        return new ZipSwap.Result(w.toByteArray(), "swapped " + sites[0] + " zlib stream construction(s)");
    }
}
