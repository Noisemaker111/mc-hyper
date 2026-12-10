// Deliberate-bug agent for proving the parity oracle (never shipped): makes the block-collision kernel slightly wrong.
// Structural match, no names: in game classes, every method shaped (...D)D that loads the collision epsilon 1.0E-7 gets
// eps=<value> instead (default 0.03), so entity boxes can sink a few hundredths of a block into walls and floors.
package mchyper.inject;

import java.lang.instrument.*;
import java.security.ProtectionDomain;
import org.objectweb.asm.*;

public final class Inject implements ClassFileTransformer {
  private final double eps;
  private int patched;

  private Inject(double eps) { this.eps = eps; }

  public static void premain(String args, Instrumentation inst) {
    double eps = 0.03;
    if (args != null) for (String kv : args.split(",")) if (kv.startsWith("eps=")) eps = Double.parseDouble(kv.substring(4));
    inst.addTransformer(new Inject(eps));
    System.err.println("[mchyper-inject] collision epsilon 1.0E-7 -> " + eps + " in (...D)D methods");
  }

  @Override
  public byte[] transform(ClassLoader loader, String name, Class<?> cls, ProtectionDomain pd, byte[] bytes) {
    if (name == null || name.startsWith("java/") || name.startsWith("jdk/") || name.startsWith("sun/") || name.startsWith("org/objectweb/")
        || name.startsWith("io/netty/") || name.startsWith("com/google/") || name.startsWith("it/unimi/") || name.startsWith("mchyper/")) return null;
    if (!contains(bytes, 0x3E7AD7F29ABCAF48L)) return null; // 1.0E-7 as raw double bits, cheap prefilter
    try {
      ClassReader cr = new ClassReader(bytes);
      ClassWriter cw = new ClassWriter(cr, 0);
      final boolean[] changed = {false};
      cr.accept(new ClassVisitor(Opcodes.ASM9, cw) {
        @Override
        public MethodVisitor visitMethod(int acc, String mname, String desc, String sig, String[] ex) {
          MethodVisitor mv = super.visitMethod(acc, mname, desc, sig, ex);
          if (!desc.endsWith(")D") || !desc.substring(0, desc.indexOf(')')).contains("D")) return mv;
          return new MethodVisitor(Opcodes.ASM9, mv) {
            @Override
            public void visitLdcInsn(Object v) {
              if (v instanceof Double && (Double) v == 1.0E-7) { changed[0] = true; super.visitLdcInsn(eps); }
              else super.visitLdcInsn(v);
            }
          };
        }
      }, 0);
      if (!changed[0]) return null;
      System.err.println("[mchyper-inject] patched " + name + " (" + (++patched) + ")");
      return cw.toByteArray();
    } catch (Throwable t) {
      System.err.println("[mchyper-inject] " + name + ": " + t);
      return null;
    }
  }

  private static boolean contains(byte[] b, long bits) {
    for (int i = 0; i + 8 <= b.length; i++) {
      if (b[i] != (byte) (bits >>> 56)) continue;
      long v = 0;
      for (int k = 0; k < 8; k++) v = (v << 8) | (b[i + k] & 0xff);
      if (v == bits) return true;
    }
    return false;
  }
}
