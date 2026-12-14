// Compiled aquifer (Stage 4.2d): the per-block aquifer decision of the noise fill, with the
// identical block, the identical fluid-update flag and every random draw in stock's order.
//
// What stock does per block (Aquifer$NoiseBasedAquifer.computeSubstance, 1.21.1): density > 0
// is solid; a block the global fluid picker puts in lava is lava; otherwise it ranks the 12
// aquifer centres around the block (2 x 3 x 2 grid cells, each centre drawn once per chunk
// from the positional random), takes the nearest centre's fluid status, and when the two
// nearest are about equally close it adds a pressure term per pair (which may read the
// barrier noise) that can turn the block solid.
//
// What this does differently, all exact:
//  - Centres live in flat int arrays; statuses in an array indexed as stock indexes them.
//  - The sky shortcut. For a block whose y is at least 5 above every fluid level among its
//    12 candidate centres, every branch of stock's decision ends in AIR: the nearest status
//    is air there, and each pressure term is negative without reading the barrier (the
//    pressure's y offset puts it below -2, so stock's own clamp skips the noise). So the
//    block is AIR without the search. The threshold is computed once per grid cell (its 12
//    centres drawn in stock's order first, so every positional draw still happens at the
//    block where stock makes it). The fluid-update flag of such a block depends on the
//    two nearest distances; it is computed only if someone asks for it (doFill does not:
//    it asks only for blocks that are not air).
//  - Everything else (lava, below the threshold, cells at the edge of the chunk's grid) runs
//    stock's decision operation for operation, with stock's ties and stock's index aliasing.
//  - A fluid status is computed by the stock aquifer's own method (surface sampling,
//    floodedness, spread, lava), on the stock instance this one replaces.
//
// How it is installed. NoiseChunk builds its aquifer in its constructor and reads it through
// a field (the block filler and doFill both ask the chunk). After the aquifer exists, the
// constructor maps the compiled finalDensity once more (cache_all_in_cell(add(finalDensity,
// beardifier))), so the compiled segment's mapAll sees the chunk's visitor: the chunk is
// the visitor's one captured context, the aquifer its one field of an aquifer-shaped type
// (an interface with (FunctionContext, double) -> state and () -> boolean). It is replaced
// only when the stock aquifer's class is the one this file reimplements: its bytecode with
// every name stripped (fields, methods and classes become tokens in order of appearance),
// plus the bodies of the static and final helpers it calls, hashes to EXPECTED. A mixin into
// the aquifer, another algorithm (a new version that changed it) or the disabled aquifer
// hash differently and stay stock; so does any chunk where any step above is unsure.
package mchyper.density;

import java.io.InputStream;
import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.lang.invoke.VarHandle;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.security.MessageDigest;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import net.minecraft.core.BlockPos;
import net.minecraft.util.RandomSource;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.levelgen.Aquifer;
import net.minecraft.world.level.levelgen.DensityFunction;
import net.minecraft.world.level.levelgen.PositionalRandomFactory;
import org.objectweb.asm.ClassReader;
import org.objectweb.asm.ClassVisitor;
import org.objectweb.asm.FieldVisitor;
import org.objectweb.asm.Handle;
import org.objectweb.asm.Label;
import org.objectweb.asm.MethodVisitor;
import org.objectweb.asm.Opcodes;
import org.objectweb.asm.Type;

public final class CompiledAquifer implements Aquifer {

  /** Vanilla 1.21.1's NoiseBasedAquifer (and the helpers it calls), names stripped. */
  public static final String EXPECTED = "503b13c74b074fcf";

  /** -Dmchyper.fill.aquifer=stock keeps every chunk's stock aquifer (A/B of this file alone). */
  static final boolean OFF = "stock".equals(System.getProperty("mchyper.fill.aquifer"));
  /** -Dmchyper.fill.aquifer.count=true counts which path each block took (costs a little). */
  static final boolean COUNT = Boolean.getBoolean("mchyper.fill.aquifer.count");
  static final String[] PATHS = {"calls", "solid", "lava", "sky", "full", "nearest_only", "water_over_lava", "pressure_solid",
      "pressure_kept", "barrier_reads", "draws", "statuses", "sky_cells", "edge_cells", "flags_asked", "flags_resolved"};
  static final long[] N = new long[PATHS.length];
  private static final int CALLS = 0, SOLID = 1, LAVA_P = 2, SKY = 3, FULL = 4, NEAREST = 5, WOL = 6, PSOLID = 7, PKEPT = 8,
      BARRIER = 9, DRAWS = 10, STATUSES = 11, SKYCELLS = 12, EDGE = 13, ASKED = 14, RESOLVED = 15;

  public static String counts() {
    StringBuilder sb = new StringBuilder();
    for (int i = 0; i < PATHS.length; i++) sb.append(i == 0 ? "" : " ").append(PATHS[i]).append('=').append(N[i]);
    return sb.toString();
  }

  private static final BlockState AIR = Blocks.AIR.defaultBlockState();
  private static final BlockState LAVA = Blocks.LAVA.defaultBlockState();
  private static final double FLOWING = similarity(100, 144);   // stock: similarity(Mth.square(10), Mth.square(12))

  // ------------------------------------------------------------------ install

  /** Result of one install attempt from a NoiseChunk's visitor. */
  enum Install { DONE, RETRY }

  /** Called from a compiled segment's mapAll with the NoiseChunk's visitor. DONE once this
   *  chunk's aquifer is replaced or known to stay stock; RETRY while it does not exist yet. */
  static Install tryInstall(DensityFunction.Visitor v, CompiledFill.Stats stats) {
    if (OFF) return stock(stats, "off by -Dmchyper.fill.aquifer=stock");
    Object chunk = null;
    try {
      for (Field f : v.getClass().getDeclaredFields()) {
        if (Modifier.isStatic(f.getModifiers()) || f.getType().isPrimitive()) continue;
        f.setAccessible(true);
        Object o = f.get(v);
        if (o instanceof DensityFunction.ContextProvider && o instanceof DensityFunction.FunctionContext) {
          if (chunk != null) return stock(stats, "visitor holds two chunk-shaped contexts");
          chunk = o;
        }
      }
    } catch (ReflectiveOperationException | RuntimeException e) { return stock(stats, "visitor not readable"); }
    if (chunk == null) return stock(stats, "visitor holds no chunk-shaped context");
    Field slot = AQUIFER_FIELD.get(chunk.getClass());
    if (slot == null) return stock(stats, "chunk has no single aquifer-shaped field");
    Object stockAq;
    try { stockAq = slot.get(chunk); } catch (IllegalAccessException e) { return stock(stats, "aquifer field not readable"); }
    if (stockAq == null) return Install.RETRY;
    if (stockAq instanceof CompiledAquifer) return Install.DONE;
    Shape sh = SHAPES.get(stockAq.getClass());
    if (!sh.ok) return stock(stats, sh.why);
    try {
      slot.set(chunk, new CompiledAquifer(sh, stockAq));
    } catch (ReflectiveOperationException | RuntimeException e) { return stock(stats, "aquifer not replaceable: " + e); }
    stats.aquifers.increment();
    return Install.DONE;
  }

  private static Install stock(CompiledFill.Stats stats, String why) {
    stats.aquiferStock.increment();
    stats.aquiferStockWhy.computeIfAbsent(why, k -> new java.util.concurrent.atomic.LongAdder()).increment();
    return Install.DONE;
  }

  /** The chunk class's one instance field whose type is aquifer-shaped (searching superclasses too). */
  private static final ClassValue<Field> AQUIFER_FIELD = new ClassValue<>() {
    @Override protected Field computeValue(Class<?> c) {
      Field found = null;
      for (Class<?> k = c; k != null && k != Object.class; k = k.getSuperclass()) {
        for (Field f : k.getDeclaredFields()) {
          if (Modifier.isStatic(f.getModifiers()) || !aquiferShaped(f.getType())) continue;
          if (found != null) return null;
          found = f;
        }
      }
      if (found == null) return null;
      try { found.setAccessible(true); } catch (RuntimeException e) { return null; }
      return found;
    }
  };

  /** An interface whose abstract methods are exactly (FunctionContext, double) -> reference and () -> boolean. */
  static boolean aquiferShaped(Class<?> t) {
    if (!t.isInterface()) return false;
    int sub = 0, flag = 0, other = 0;
    for (Method m : t.getMethods()) {
      if (!Modifier.isAbstract(m.getModifiers())) continue;
      Class<?>[] p = m.getParameterTypes();
      if (p.length == 2 && p[0] == DensityFunction.FunctionContext.class && p[1] == double.class && !m.getReturnType().isPrimitive()) sub++;
      else if (p.length == 0 && m.getReturnType() == boolean.class) flag++;
      else other++;
    }
    return sub == 1 && flag == 1 && other == 0;
  }

  // ------------------------------------------------------------------ shape (once per aquifer class)

  static final class Shape {
    boolean ok;
    String why = "", hash = "";
    Field[] dfs, ints;
    Field rf, picker, statusArr;
    MethodHandle computeFluid;      // (Object stock, int, int, int) -> Object (a fluid status)
    VarHandle level;                // fluid status -> its int level
  }

  private static final ClassValue<Shape> SHAPES = new ClassValue<>() {
    @Override protected Shape computeValue(Class<?> c) { return shape(c); }
  };

  private static Shape shape(Class<?> c) {
    Shape s = new Shape();
    try {
      byte[] bytes = classBytes(c);
      if (bytes == null) { s.why = "aquifer class bytes not found"; return s; }
      s.hash = fingerprint(bytes, c.getClassLoader());
      if (!s.hash.equals(EXPECTED)) {
        s.why = "aquifer class shape " + s.hash + " is not the one reimplemented (" + EXPECTED + ")";
        if (Boolean.getBoolean("mchyper.fill.debug")) System.err.println(canonical(bytes, c.getClassLoader()));
        return s;
      }
      // The hash pins the declared fields' order and use, so roles follow from declaration order.
      List<Field> dfs = new ArrayList<>(), ints = new ArrayList<>(), rfs = new ArrayList<>(), pickers = new ArrayList<>(), arrs = new ArrayList<>();
      for (String name : declaredFieldOrder(bytes)) {
        Field f = c.getDeclaredField(name);
        if (Modifier.isStatic(f.getModifiers())) continue;
        f.setAccessible(true);
        Class<?> t = f.getType();
        if (t == DensityFunction.class) dfs.add(f);
        else if (t == int.class) ints.add(f);
        else if (t == PositionalRandomFactory.class) rfs.add(f);
        else if (t == Aquifer.FluidPicker.class) pickers.add(f);
        else if (t.isArray() && t.getComponentType() == Aquifer.FluidStatus.class) arrs.add(f);
      }
      if (dfs.size() != 6 || ints.size() != 5 || rfs.size() != 1 || pickers.size() != 1 || arrs.size() != 1) { s.why = "aquifer fields not as pinned"; return s; }
      s.dfs = dfs.toArray(new Field[0]);
      s.ints = ints.toArray(new Field[0]);
      s.rf = rfs.get(0); s.picker = pickers.get(0); s.statusArr = arrs.get(0);
      Method cf = null;
      for (Method m : c.getDeclaredMethods()) {
        Class<?>[] p = m.getParameterTypes();
        if (!Modifier.isStatic(m.getModifiers()) && p.length == 3 && p[0] == int.class && p[1] == int.class && p[2] == int.class
            && m.getReturnType() == Aquifer.FluidStatus.class) {
          if (cf != null) { s.why = "two fluid-status methods"; return s; }
          cf = m;
        }
      }
      if (cf == null) { s.why = "no fluid-status method"; return s; }
      cf.setAccessible(true);
      s.computeFluid = MethodHandles.lookup().unreflect(cf).asType(MethodType.methodType(Object.class, Object.class, int.class, int.class, int.class));
      Field lvl = null;
      for (Field f : Aquifer.FluidStatus.class.getDeclaredFields()) {
        if (Modifier.isStatic(f.getModifiers()) || f.getType() != int.class) continue;
        if (lvl != null) { s.why = "fluid status has two int fields"; return s; }
        lvl = f;
      }
      if (lvl == null) { s.why = "fluid status has no level"; return s; }
      s.level = MethodHandles.privateLookupIn(Aquifer.FluidStatus.class, MethodHandles.lookup()).unreflectVarHandle(lvl);
      s.ok = true;
    } catch (Throwable e) {
      s.ok = false;
      s.why = "aquifer shape check failed: " + e;
    }
    return s;
  }

  public static byte[] classBytes(Class<?> c) throws java.io.IOException {
    ClassLoader l = c.getClassLoader();
    String res = c.getName().replace('.', '/') + ".class";
    try (InputStream in = l == null ? ClassLoader.getSystemResourceAsStream(res) : l.getResourceAsStream(res)) {
      return in == null ? null : in.readAllBytes();
    }
  }

  private static List<String> declaredFieldOrder(byte[] bytes) {
    List<String> out = new ArrayList<>();
    new ClassReader(bytes).accept(new ClassVisitor(Opcodes.ASM9) {
      @Override public FieldVisitor visitField(int access, String name, String desc, String sig, Object value) { out.add(name); return null; }
    }, ClassReader.SKIP_CODE | ClassReader.SKIP_DEBUG | ClassReader.SKIP_FRAMES);
    return out;
  }

  /** First 16 hex digits of SHA-256 over the canonical form. */
  public static String fingerprint(byte[] bytes, ClassLoader loader) {
    try {
      byte[] d = MessageDigest.getInstance("SHA-256").digest(canonical(bytes, loader).getBytes(java.nio.charset.StandardCharsets.UTF_8));
      StringBuilder sb = new StringBuilder();
      for (int i = 0; i < 8; i++) sb.append(String.format("%02x", d[i]));
      return sb.toString();
    } catch (java.security.NoSuchAlgorithmException e) { throw new IllegalStateException(e); }
  }

  /** The class with every non-JDK name replaced by a token in order of first appearance (its
   *  own members in declaration order), debug info and frames dropped; then the bodies of the
   *  static, constructor and final methods it calls outside the JDK, two levels deep. */
  public static String canonical(byte[] bytes, ClassLoader loader) {
    Canon k = new Canon(loader);
    k.root(bytes);
    return k.sb.toString();
  }

  private static final class Canon {
    final StringBuilder sb = new StringBuilder();
    final Map<String, String> classes = new HashMap<>(), members = new HashMap<>();
    final ArrayDeque<Object[]> callees = new ArrayDeque<>();
    final Set<String> queued = new HashSet<>();
    final ClassLoader loader;
    String self;

    Canon(ClassLoader loader) { this.loader = loader; }

    static boolean jdk(String internal) { return internal.startsWith("java/") || internal.startsWith("javax/") || internal.startsWith("jdk/"); }

    String cls(String internal) {
      if (internal.startsWith("[")) return desc(internal);
      if (jdk(internal)) return internal;
      return classes.computeIfAbsent(internal, x -> "C" + classes.size());
    }

    String desc(String d) {
      StringBuilder out = new StringBuilder();
      for (int i = 0; i < d.length(); i++) {
        char ch = d.charAt(i);
        if (ch == 'L') {
          int e = d.indexOf(';', i);
          out.append('L').append(cls(d.substring(i + 1, e))).append(';');
          i = e;
        } else out.append(ch);
      }
      return out.toString();
    }

    String member(String owner, String name, String desc) {
      if (jdk(owner) || name.startsWith("<")) return name;
      return members.computeIfAbsent(owner + '.' + name + desc, x -> "m" + members.size());
    }

    void root(byte[] bytes) {
      ClassReader cr = new ClassReader(bytes);
      self = cr.getClassName();
      cls(self);
      // Declare own members first, so their tokens follow declaration order.
      cr.accept(new ClassVisitor(Opcodes.ASM9) {
        @Override public FieldVisitor visitField(int a, String n, String d, String s, Object v) { member(self, n, d); return null; }
        @Override public MethodVisitor visitMethod(int a, String n, String d, String s, String[] e) { member(self, n, d); return null; }
      }, ClassReader.SKIP_CODE | ClassReader.SKIP_DEBUG | ClassReader.SKIP_FRAMES);
      cr.accept(new ClassVisitor(Opcodes.ASM9) {
        @Override public void visit(int v, int access, String name, String sig, String sup, String[] itfs) {
          sb.append("class ").append(access & (Opcodes.ACC_FINAL | Opcodes.ACC_INTERFACE | Opcodes.ACC_ABSTRACT))
              .append(' ').append(cls(sup == null ? "java/lang/Object" : sup));
          for (String i : itfs) sb.append(' ').append(cls(i));
          sb.append('\n');
        }
        @Override public FieldVisitor visitField(int access, String n, String d, String s, Object value) {
          sb.append("field ").append(access & (Opcodes.ACC_STATIC | Opcodes.ACC_FINAL)).append(' ').append(member(self, n, d)).append(' ')
              .append(desc(d)).append(' ').append(value).append('\n');
          return null;
        }
        @Override public MethodVisitor visitMethod(int access, String n, String d, String s, String[] e) {
          sb.append("method ").append(access & (Opcodes.ACC_STATIC | Opcodes.ACC_PRIVATE | Opcodes.ACC_ABSTRACT)).append(' ')
              .append(member(self, n, d)).append(' ').append(desc(d)).append('\n');
          return body(0);
        }
      }, ClassReader.SKIP_DEBUG | ClassReader.SKIP_FRAMES);
      while (!callees.isEmpty()) {
        Object[] c = callees.poll();
        callee((String) c[0], (String) c[1], (String) c[2], (Integer) c[3]);
      }
    }

    void callee(String owner, String name, String desc, int depth) {
      sb.append("callee ").append(member(owner, name, desc)).append(' ').append(this.desc(desc)).append('\n');
      try {
        Class<?> k = Class.forName(owner.replace('/', '.'), false, loader);
        for (; k != null; k = k.getSuperclass()) {
          byte[] b = classBytes(k);
          if (b == null) break;
          boolean[] found = {false};
          new ClassReader(b).accept(new ClassVisitor(Opcodes.ASM9) {
            @Override public MethodVisitor visitMethod(int access, String n, String d, String s, String[] e) {
              if (!n.equals(name) || !d.equals(desc)) return null;
              found[0] = true;
              sb.append(" access ").append(access & (Opcodes.ACC_STATIC | Opcodes.ACC_FINAL | Opcodes.ACC_PRIVATE)).append('\n');
              return body(depth);
            }
          }, ClassReader.SKIP_DEBUG | ClassReader.SKIP_FRAMES);
          if (found[0]) return;
        }
        sb.append(" unresolved\n");
      } catch (Exception e) { sb.append(" unresolved ").append(e.getClass().getSimpleName()).append('\n'); }
    }

    MethodVisitor body(int depth) {
      Map<Label, Integer> labels = new HashMap<>();
      return new MethodVisitor(Opcodes.ASM9) {
        String l(Label x) { return "L" + labels.computeIfAbsent(x, y -> labels.size()); }
        void op(int opcode) { sb.append(' ').append(opcode); }
        @Override public void visitInsn(int o) { op(o); }
        @Override public void visitIntInsn(int o, int v) { op(o); sb.append(':').append(v); }
        @Override public void visitVarInsn(int o, int v) { op(o); sb.append(':').append(v); }
        @Override public void visitTypeInsn(int o, String t) { op(o); sb.append(':').append(cls(t)); }
        @Override public void visitFieldInsn(int o, String owner, String n, String d) { op(o); sb.append(':').append(cls(owner)).append('.').append(member(owner, n, d)).append(':').append(desc(d)); }
        @Override public void visitMethodInsn(int o, String owner, String n, String d, boolean itf) {
          op(o); sb.append(':').append(cls(owner)).append('.').append(member(owner, n, d)).append(':').append(desc(d)).append(itf ? "I" : "");
          if (jdk(owner) || owner.equals(self) || itf || o == Opcodes.INVOKEINTERFACE || depth >= 2) return;
          boolean body = o == Opcodes.INVOKESTATIC || o == Opcodes.INVOKESPECIAL || finalTarget(owner, n, d);
          if (body && queued.add(owner + '.' + n + d)) callees.add(new Object[]{owner, n, d, depth + 1});
        }
        @Override public void visitInvokeDynamicInsn(String n, String d, Handle bsm, Object... args) {
          sb.append(" indy:").append(desc(d)).append(':').append(handle(bsm));
          for (Object a : args) sb.append(',').append(constant(a));
        }
        @Override public void visitJumpInsn(int o, Label x) { op(o); sb.append(':').append(l(x)); }
        @Override public void visitLabel(Label x) { sb.append(' ').append(l(x)).append(':'); }
        @Override public void visitLdcInsn(Object v) { sb.append(" ldc:").append(constant(v)); }
        @Override public void visitIincInsn(int v, int inc) { sb.append(" iinc:").append(v).append(',').append(inc); }
        @Override public void visitTableSwitchInsn(int min, int max, Label dflt, Label... ls) {
          sb.append(" tswitch:").append(min).append(',').append(max).append(',').append(l(dflt));
          for (Label x : ls) sb.append(',').append(l(x));
        }
        @Override public void visitLookupSwitchInsn(Label dflt, int[] keys, Label[] ls) {
          sb.append(" lswitch:").append(l(dflt));
          for (int i = 0; i < keys.length; i++) sb.append(',').append(keys[i]).append('>').append(l(ls[i]));
        }
        @Override public void visitMultiANewArrayInsn(String d, int dims) { sb.append(" multianew:").append(desc(d)).append(',').append(dims); }
        @Override public void visitTryCatchBlock(Label a, Label b, Label h, String t) { sb.append(" try:").append(l(a)).append(',').append(l(b)).append(',').append(l(h)).append(',').append(t == null ? "*" : cls(t)); }
        @Override public void visitEnd() { sb.append('\n'); }
      };
    }

    boolean finalTarget(String owner, String name, String desc) {
      try {
        Class<?> k = Class.forName(owner.replace('/', '.'), false, loader);
        for (Class<?> c = k; c != null; c = c.getSuperclass()) {
          for (Method m : c.getDeclaredMethods()) {
            if (m.getName().equals(name) && Type.getMethodDescriptor(m).equals(desc))
              return Modifier.isFinal(m.getModifiers()) || Modifier.isFinal(k.getModifiers()) || Modifier.isPrivate(m.getModifiers());
          }
        }
      } catch (Throwable e) { /* unresolved: no body */ }
      return false;
    }

    String handle(Handle h) { return h.getTag() + ":" + cls(h.getOwner()) + "." + member(h.getOwner(), h.getName(), h.getDesc()) + ":" + desc(h.getDesc()); }

    String constant(Object v) {
      if (v instanceof Type t) return t.getSort() == Type.METHOD ? desc(t.getDescriptor()) : desc(t.getDescriptor());
      if (v instanceof Handle h) return handle(h);
      if (v instanceof Double d) return "D" + Long.toHexString(Double.doubleToRawLongBits(d));
      if (v instanceof Float f) return "F" + Integer.toHexString(Float.floatToRawIntBits(f));
      return v.getClass().getSimpleName() + v;
    }
  }

  // ------------------------------------------------------------------ the aquifer

  private final Object stock;            // the replaced stock aquifer: computes fluid statuses
  private final MethodHandle computeFluid;
  private final VarHandle level;
  private final DensityFunction barrier;
  private final PositionalRandomFactory rf;
  private final Aquifer.FluidPicker picker;
  private final int minGridX, minGridY, minGridZ, gsx, gsy, gsz;
  private final int[] lx, ly, lz;
  private final boolean[] drawn;
  private final Aquifer.FluidStatus[] statuses;
  // Per grid cell (the base of a 12-centre neighbourhood): its centres drawn, how many of their
  // statuses are known (in candidate order), and the highest fluid level among those.
  private final boolean[] cellDrawn;
  private final byte[] skyKnown;
  private final int[] skyMax;
  private final int[] offs = new int[12];   // index offsets of the 12 candidates from the cell base, stock's order

  private boolean flag, pending;
  private int px, py, pz;
  // stock's search result, kept in fields so the search can be shared
  private int d1, d2, d3, n1, n2, n3;
  private double barrierValue;

  CompiledAquifer(Shape sh, Object stockAq) throws IllegalAccessException {
    this.stock = stockAq;
    this.computeFluid = sh.computeFluid;
    this.level = sh.level;
    this.barrier = (DensityFunction) sh.dfs[0].get(stockAq);
    this.rf = (PositionalRandomFactory) sh.rf.get(stockAq);
    this.picker = (Aquifer.FluidPicker) sh.picker.get(stockAq);
    this.minGridX = sh.ints[0].getInt(stockAq);
    this.minGridY = sh.ints[1].getInt(stockAq);
    this.minGridZ = sh.ints[2].getInt(stockAq);
    this.gsx = sh.ints[3].getInt(stockAq);
    this.gsz = sh.ints[4].getInt(stockAq);
    int n = ((Object[]) sh.statusArr.get(stockAq)).length;
    this.gsy = n / (gsx * gsz);
    lx = new int[n]; ly = new int[n]; lz = new int[n];
    drawn = new boolean[n];
    statuses = new Aquifer.FluidStatus[n];
    cellDrawn = new boolean[n];
    skyKnown = new byte[n];
    skyMax = new int[n];
    java.util.Arrays.fill(skyMax, Integer.MIN_VALUE);
    // index(gx + a, gy + b, gz + c) is linear: base (gx, gy - 1, gz) plus a + c*gsx + (b+1)*gsx*gsz
    int k = 0;
    for (int a = 0; a <= 1; a++) for (int b = -1; b <= 1; b++) for (int c = 0; c <= 1; c++) offs[k++] = a + c * gsx + (b + 1) * gsx * gsz;
  }

  /** Fluid statuses computed so far, by this aquifer or (any other object) by a stock one of the pinned shape. */
  static int statusCount(Object aq) {
    Object[] arr;
    if (aq instanceof CompiledAquifer ca) arr = ca.statuses;
    else {
      Shape sh = SHAPES.get(aq.getClass());
      if (!sh.ok) return -1;
      try { arr = (Object[]) sh.statusArr.get(aq); } catch (IllegalAccessException e) { return -1; }
    }
    int n = 0;
    for (Object o : arr) if (o != null) n++;
    return n;
  }

  private int index(int x, int y, int z) { return ((y - minGridY) * gsz + (z - minGridZ)) * gsx + (x - minGridX); }

  private static double similarity(int a, int b) { return 1.0 - Math.abs(b - a) / 25.0; }

  @Override public boolean shouldScheduleFluidUpdate() {
    if (COUNT) N[ASKED]++;
    if (pending) {
      if (COUNT) N[RESOLVED]++;
      pending = false;
      int gx = Math.floorDiv(px - 5, 16), gy = Math.floorDiv(py + 1, 12), gz = Math.floorDiv(pz - 5, 16);
      search(px, py, pz, index(gx, gy - 1, gz), gx, gy, gz);
      double s = similarity(d1, d2);
      flag = s <= 0.0 ? s >= FLOWING : true;
    }
    return flag;
  }

  @Override public BlockState computeSubstance(DensityFunction.FunctionContext ctx, double density) {
    int x = ctx.blockX(), y = ctx.blockY(), z = ctx.blockZ();
    if (COUNT) N[CALLS]++;
    pending = false;
    if (density > 0.0) {
      if (COUNT) N[SOLID]++;
      flag = false;
      return null;
    }
    if (picker.computeFluid(x, y, z).at(y).is(Blocks.LAVA)) {
      if (COUNT) N[LAVA_P]++;
      flag = false;
      return LAVA;
    }
    int gx = Math.floorDiv(x - 5, 16), gy = Math.floorDiv(y + 1, 12), gz = Math.floorDiv(z - 5, 16);
    int bx = gx - minGridX, by = gy - 1 - minGridY, bz = gz - minGridZ;
    if (bx >= 0 && bx < gsx - 1 && by >= 0 && by < gsy - 2 && bz >= 0 && bz < gsz - 1) {
      int base = (by * gsz + bz) * gsx + bx;
      if (!cellDrawn[base]) drawCell(base, gx, gy, gz);
      if (sky(base, y)) {
        if (COUNT) N[SKY]++;
        pending = true; px = x; py = y; pz = z;
        return AIR;
      }
      return full(ctx, density, x, y, z, base, gx, gy, gz);
    }
    if (COUNT) N[EDGE]++;
    return full(ctx, density, x, y, z, index(gx, gy - 1, gz), gx, gy, gz);
  }

  /** The cell's 12 centres not drawn yet, in stock's order: where stock's search would draw them. */
  private void drawCell(int base, int gx, int gy, int gz) {
    if (COUNT) N[SKYCELLS]++;
    int k = 0;
    for (int a = 0; a <= 1; a++)
      for (int b = -1; b <= 1; b++)
        for (int c = 0; c <= 1; c++) {
          int i = base + offs[k++];
          if (!drawn[i]) draw(i, gx + a, gy + b, gz + c);
        }
    cellDrawn[base] = true;
  }

  /** True when y is at least 5 above every fluid level among the cell's 12 centres. Statuses
   *  are computed one at a time, only while y is still above all levels known so far, so a
   *  block below one of them costs no status stock would not compute. */
  private boolean sky(int base, int y) {
    int k = skyKnown[base], m = skyMax[base];
    while (true) {
      if (m != Integer.MIN_VALUE && (m >= Integer.MAX_VALUE - 5 || y < m + 5)) {
        if (k != skyKnown[base]) { skyKnown[base] = (byte) k; skyMax[base] = m; }
        return false;
      }
      if (k == 12) {
        if (k != skyKnown[base]) { skyKnown[base] = (byte) k; skyMax[base] = m; }
        return true;
      }
      int lv = (int) level.get(status(base + offs[k++]));
      if (lv > m) m = lv;
    }
  }

  private void draw(int i, int gx, int gy, int gz) {
    if (COUNT) N[DRAWS]++;
    RandomSource r = rf.at(gx, gy, gz);
    long pos = BlockPos.asLong(gx * 16 + r.nextInt(10), gy * 12 + r.nextInt(9), gz * 16 + r.nextInt(10));
    lx[i] = BlockPos.getX(pos); ly[i] = BlockPos.getY(pos); lz[i] = BlockPos.getZ(pos);
    drawn[i] = pos != Long.MAX_VALUE;     // stock's "not drawn" sentinel
  }

  /** Stock's status of the centre in slot i: the slot of the cell the centre lies in. */
  private Aquifer.FluidStatus status(int i) {
    int s = index(Math.floorDiv(lx[i], 16), Math.floorDiv(ly[i], 12), Math.floorDiv(lz[i], 16));
    Aquifer.FluidStatus f = statuses[s];
    if (f != null) return f;
    if (COUNT) N[STATUSES]++;
    try { f = (Aquifer.FluidStatus) (Object) computeFluid.invokeExact(stock, lx[i], ly[i], lz[i]); }
    catch (RuntimeException | Error e) { throw e; }
    catch (Throwable e) { throw new IllegalStateException(e); }
    statuses[s] = f;
    return f;
  }

  /** Stock's ranking of the 12 centres: order, ties (>=) and draw-on-miss as stock (the
   *  index of candidate (a, b, c) is base + offs[k], the same int as stock's getIndex). */
  private void search(int x, int y, int z, int base, int gx, int gy, int gz) {
    int a1 = Integer.MAX_VALUE, a2 = Integer.MAX_VALUE, a3 = Integer.MAX_VALUE, i1 = 0, i2 = 0, i3 = 0;
    int[] offs = this.offs;
    for (int k = 0; k < 12; k++) {
          int i = base + offs[k];
          if (!drawn[i]) draw(i, gx + k / 6, gy + (k / 2) % 3 - 1, gz + k % 2);
          int dx = lx[i] - x, dy = ly[i] - y, dz = lz[i] - z;
          int d = dx * dx + dy * dy + dz * dz;
          if (a1 >= d) { i3 = i2; i2 = i1; i1 = i; a3 = a2; a2 = a1; a1 = d; }
          else if (a2 >= d) { i3 = i2; i2 = i; a3 = a2; a2 = d; }
          else if (a3 >= d) { i3 = i; a3 = d; }
    }
    d1 = a1; d2 = a2; d3 = a3; n1 = i1; n2 = i2; n3 = i3;
  }

  /** Stock's decision, operation for operation, after the lava check. */
  private BlockState full(DensityFunction.FunctionContext ctx, double density, int x, int y, int z, int base, int gx, int gy, int gz) {
    if (COUNT) N[FULL]++;
    search(x, y, z, base, gx, gy, gz);
    int i2 = n2, i3 = n3, e1 = d1, e2 = d2, e3 = d3;
    Aquifer.FluidStatus s1 = status(n1);
    double sim12 = similarity(e1, e2);
    BlockState st = s1.at(y);
    if (sim12 <= 0.0) {
      if (COUNT) N[NEAREST]++;
      flag = sim12 >= FLOWING;
      return st;
    }
    if (st.is(Blocks.WATER) && picker.computeFluid(x, y - 1, z).at(y - 1).is(Blocks.LAVA)) {
      if (COUNT) N[WOL]++;
      flag = true;
      return st;
    }
    barrierValue = Double.NaN;
    Aquifer.FluidStatus s2 = status(i2);
    double p = sim12 * pressure(ctx, y, s1, s2);
    if (density + p > 0.0) { if (COUNT) N[PSOLID]++; flag = false; return null; }
    Aquifer.FluidStatus s3 = status(i3);
    double sim13 = similarity(e1, e3);
    if (sim13 > 0.0) {
      double q = sim12 * sim13 * pressure(ctx, y, s1, s3);
      if (density + q > 0.0) { if (COUNT) N[PSOLID]++; flag = false; return null; }
    }
    double sim23 = similarity(e2, e3);
    if (sim23 > 0.0) {
      double q = sim12 * sim23 * pressure(ctx, y, s2, s3);
      if (density + q > 0.0) { if (COUNT) N[PSOLID]++; flag = false; return null; }
    }
    if (COUNT) N[PKEPT]++;
    flag = true;
    return st;
  }

  /** Stock's calculatePressure; the barrier is read at most once per block (NaN means unread, as stock's MutableDouble). */
  private double pressure(DensityFunction.FunctionContext ctx, int y, Aquifer.FluidStatus a, Aquifer.FluidStatus b) {
    BlockState sa = a.at(y), sb = b.at(y);
    if ((!sa.is(Blocks.LAVA) || !sb.is(Blocks.WATER)) && (!sa.is(Blocks.WATER) || !sb.is(Blocks.LAVA))) {
      int la = (int) level.get(a), lb = (int) level.get(b);
      int diff = Math.abs(la - lb);
      if (diff == 0) return 0.0;
      double avg = 0.5 * (la + lb);
      double off = y + 0.5 - avg;
      double half = diff / 2.0;
      double v = half - Math.abs(off);
      double w;
      if (off > 0.0) {
        double u = 0.0 + v;
        w = u > 0.0 ? u / 1.5 : u / 2.5;
      } else {
        double u = 3.0 + v;
        w = u > 0.0 ? u / 3.0 : u / 10.0;
      }
      double bar;
      if (!(w < -2.0) && !(w > 2.0)) {
        if (Double.isNaN(barrierValue)) {
          if (COUNT) N[BARRIER]++;
          barrierValue = barrier.compute(ctx);
        }
        bar = barrierValue;
      } else bar = 0.0;
      return 2.0 * (bar + w);
    }
    return 2.0;
  }
}
