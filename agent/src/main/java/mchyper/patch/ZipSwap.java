// Patch "zip-swap": in a discovered packet codec, `new Deflater(..)`/`new Inflater(..)` become HyperDeflater/HyperInflater (same constructor, subclass, so fields and calls stay as they were).
package mchyper.patch;

import java.util.*;
import org.objectweb.asm.*;

public final class ZipSwap {
    static final String DEFLATER = "java/util/zip/Deflater", INFLATER = "java/util/zip/Inflater";
    static final String HYPER_DEFLATER = "mchyper/bridge/HyperDeflater", HYPER_INFLATER = "mchyper/bridge/HyperInflater";
    /** Constructors HyperDeflater/HyperInflater provide; any other descriptor means we don't understand the site. */
    static final Set<String> CTORS = new HashSet<String>(Arrays.asList(
        DEFLATER + "()V", DEFLATER + "(I)V", DEFLATER + "(IZ)V", INFLATER + "()V", INFLATER + "(Z)V"));

    private ZipSwap() {}

    /** Result of one attempt: patched bytes or null, and what happened. */
    public static final class Result {
        public final byte[] bytes;
        public final String detail;
        Result(byte[] bytes, String detail) { this.bytes = bytes; this.detail = detail; }
    }

    public static Result apply(byte[] in) {
        // Pass 1: every NEW of Deflater/Inflater must be paired with a known constructor, else leave the class stock.
        final int[] news = new int[2], inits = new int[2];
        final List<String> odd = new ArrayList<String>();
        ClassReader r = new ClassReader(in);
        if (DEFLATER.equals(r.getSuperName()) || INFLATER.equals(r.getSuperName())) return new Result(null, "class extends Deflater/Inflater itself");
        r.accept(new ClassVisitor(Opcodes.ASM9) {
            @Override public MethodVisitor visitMethod(int a, String n, String d, String s, String[] e) {
                return new MethodVisitor(Opcodes.ASM9) {
                    @Override public void visitTypeInsn(int op, String type) {
                        if (op == Opcodes.NEW && DEFLATER.equals(type)) news[0]++;
                        if (op == Opcodes.NEW && INFLATER.equals(type)) news[1]++;
                    }
                    @Override public void visitMethodInsn(int op, String owner, String name, String desc, boolean itf) {
                        if (op == Opcodes.INVOKESPECIAL && "<init>".equals(name) && (DEFLATER.equals(owner) || INFLATER.equals(owner))) {
                            if (!CTORS.contains(owner + desc)) odd.add(owner + desc);
                            inits[DEFLATER.equals(owner) ? 0 : 1]++;
                        }
                    }
                };
            }
        }, ClassReader.SKIP_FRAMES | ClassReader.SKIP_DEBUG);
        if (!odd.isEmpty()) return new Result(null, "unknown constructor(s) " + odd);
        if (news[0] != inits[0] || news[1] != inits[1]) return new Result(null, "NEW/<init> counts differ " + Arrays.toString(news) + " vs " + Arrays.toString(inits));
        if (news[0] + news[1] == 0) return new Result(null, "no Deflater/Inflater construction site");
        // Pass 2: rename the type of those NEWs and their constructor calls. Frames refer to uninitialized values by label,
        // and HyperDeflater/HyperInflater are subclasses, so stack maps and field types stay valid untouched.
        ClassWriter w = new ClassWriter(r, 0);
        r.accept(new ClassVisitor(Opcodes.ASM9, w) {
            @Override public MethodVisitor visitMethod(int a, String n, String d, String s, String[] e) {
                return new MethodVisitor(Opcodes.ASM9, super.visitMethod(a, n, d, s, e)) {
                    @Override public void visitTypeInsn(int op, String type) {
                        super.visitTypeInsn(op, op == Opcodes.NEW ? swap(type) : type);
                    }
                    @Override public void visitMethodInsn(int op, String owner, String name, String desc, boolean itf) {
                        if (op == Opcodes.INVOKESPECIAL && "<init>".equals(name)) owner = swap(owner);
                        super.visitMethodInsn(op, owner, name, desc, itf);
                    }
                };
            }
        }, 0);
        return new Result(w.toByteArray(), "swapped " + news[0] + " Deflater and " + news[1] + " Inflater construction(s)");
    }

    static String swap(String type) {
        return DEFLATER.equals(type) ? HYPER_DEFLATER : INFLATER.equals(type) ? HYPER_INFLATER : type;
    }
}
