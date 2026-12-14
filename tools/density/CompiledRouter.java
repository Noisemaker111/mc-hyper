// Compiled density-router prototype (Stage 4.2c, offline): reads the density-function
// graph NoiseChunk evaluates for a point (the graph after its Marker wrapping is made of
// interpolator/cache wrappers whose compute() is the wrapped function's compute(), so the
// point graph is the router graph with Holders resolved and Markers transparent), and
// emits one JVM class per graph: straight-line segment methods over a double[] temp array,
// in stock's exact operation order, shared subtrees (same object identity) computed once.
// Nodes not recognised by shape are called through their own compute() (Spline,
// BlendedNoise, Blend*, BeardifierMarker, mod-added types), so any graph stays correct.
//
// Recognition is by shape, never by class name alone: a candidate recogniser looks at the
// record-component signature (component types and count), then *proves* the semantics by
// probing the node's own compute() at sample points against the candidate formula applied
// to its children's stock values (bit-for-bit). Unproved shapes fall through to the
// call-through. Coordinate types are only read through public APIs (compute, minValue,
// maxValue, NoiseHolder.getValue, Mth.clamp/clampedMap), i.e. the operations stock itself
// performs, in stock's order and with stock's constants.
//
// Range pruning (bounds are [nextDown(stockMin), nextUp(stockMax)] intersected with
// outward-rounded rule bounds, finite ones only): range-choice sides proven always-in or
// always-out, Ap2 min/max dominance (strict separation, so signed-zero edges cannot flip
// a bit), and clamp saturation. A pruned proof only ever *replaces* a node by a child
// slot or a constant with the identical double bits; everything unproved is emitted.
//
// The generated class is not thread-safe (temps/coords live in instance fields, like
// NoiseChunk): use one instance per thread. fillArray loops compute(forIndex(i)), matching
// SimpleFunction's default, which is how most stock nodes fill arrays anyway.
package mchyper.density;

import java.lang.invoke.MethodHandles;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.RecordComponent;
import java.util.ArrayList;
import java.util.IdentityHashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import java.util.concurrent.atomic.AtomicReference;
import net.minecraft.core.Holder;
import net.minecraft.util.Mth;
import net.minecraft.world.level.levelgen.DensityFunction;
import org.objectweb.asm.ClassWriter;
import org.objectweb.asm.Label;
import org.objectweb.asm.MethodVisitor;
import org.objectweb.asm.Opcodes;
import org.objectweb.asm.Type;

public final class CompiledRouter {
  private CompiledRouter() {}

  /** Compile outcome: the generated DensityFunction plus the counts the scorecard prints. */
  public static final class Result {
    public DensityFunction fn;
    public int distinctReachable;
    public int nodesCompiled;   // distinct nodes with a straight-line instruction (consts included)
    public int nodesPruned;     // distinct reachable nodes skipped by a range proof
    public int nodesCalledThrough;
    public int prunesRange, prunesMinMax, prunesClamp;
    public int instructions;
    public int segments;
    public int temps;
    public final Map<String, Integer> byKind = new TreeMap<>();
    public final Map<String, Integer> calledThroughTypes = new TreeMap<>();
  }

  private static final DensityFunction.SinglePointContext[] PROBES = {
      new DensityFunction.SinglePointContext(0, 0, 0),
      new DensityFunction.SinglePointContext(37, -13, 91),
      new DensityFunction.SinglePointContext(-1000, 320, 2000),
      new DensityFunction.SinglePointContext(16, -64, 16),
      new DensityFunction.SinglePointContext(12345, 67, -999),
  };

  /** Wider probe set: transform identification (abs vs half-negative, min vs max, ...) is
   *  undecidable when every probe lands on one side, so candidates must match at all of
   *  these contexts, including deterministic pseudo-random ones across the whole height
   *  range. Wrong candidates exit on their first mismatching context. */
  static final DensityFunction.SinglePointContext[] ALL_PROBES;
  static {
    DensityFunction.SinglePointContext[] wide = new DensityFunction.SinglePointContext[PROBES.length + 64];
    System.arraycopy(PROBES, 0, wide, 0, PROBES.length);
    java.util.Random rnd = new java.util.Random(0xC0FFEE);
    for (int i = PROBES.length; i < wide.length; i++)
      wide[i] = new DensityFunction.SinglePointContext(rnd.nextInt(40001) - 20000, rnd.nextInt(1025) - 256, rnd.nextInt(40001) - 20000);
    ALL_PROBES = wide;
  }

  /** A probe child value that can actually discriminate candidate formulas (not 0/+1/-1). */
  private static boolean generic(double v) {
    return Double.isFinite(v) && v != 0.0d && v != 1.0d && v != -1.0d;
  }

  /** Adaptive probe stream: ALL_PROBES plus 512 wider deterministic contexts. Transform
   *  recognisers scan it until their probes discriminate (generic values on the needed
   *  sides); a child that stays degenerate across the whole stream is called through. */
  private static final DensityFunction.SinglePointContext[] STREAM;
  static {
    DensityFunction.SinglePointContext[] s = new DensityFunction.SinglePointContext[ALL_PROBES.length + 512];
    System.arraycopy(ALL_PROBES, 0, s, 0, ALL_PROBES.length);
    java.util.Random rnd = new java.util.Random(777);
    for (int i = ALL_PROBES.length; i < s.length; i++)
      s[i] = new DensityFunction.SinglePointContext(rnd.nextInt(60001) - 30000, rnd.nextInt(1025) - 256, rnd.nextInt(60001) - 30000);
    STREAM = s;
  }

  /** Diagnostic: -Dmchyper.compiled.noprune=true disables range pruning (self-check bisection). */
  static final boolean NOPRUNE = Boolean.getBoolean("mchyper.compiled.noprune");
  /** Diagnostic: force one Kind to call through (self-check bisection). */
  static final String BISECT = System.getProperty("mchyper.compiled.bisect", "");
  static final boolean DEBUG_REJECTS = Boolean.getBoolean("mchyper.compiled.debugrejects");

  static void reject(String why, DensityFunction node) {
    if (DEBUG_REJECTS) System.err.println("[compiled-reject] " + why + " node=" + node.getClass().getName());
  }

  /** Compile a graph. Runs on a big-stack thread: graph depth and probe recursion are unbounded. */
  public static Result compile(DensityFunction root) {
    AtomicReference<Result> out = new AtomicReference<>();
    AtomicReference<Throwable> err = new AtomicReference<>();
    Thread t = new Thread(null, () -> {
      try { out.set(new Compiler(root).run()); } catch (Throwable e) { err.set(e); }
    }, "mchyper-compiled-router", 256L * 1024 * 1024);
    t.start();
    try { t.join(); } catch (InterruptedException e) { Thread.currentThread().interrupt(); throw new RuntimeException(e); }
    if (err.get() != null) throw new RuntimeException("compiled-router compile failed", err.get());
    return out.get();
  }

  // ---------------------------------------------------------------- classification

  enum Kind {
    UNKNOWN, CONST, ALIAS, NOISE, SHIFT, SHIFTED, YCLAMP, AP2, RANGE_CHOICE,
    CLAMP, MULARG, ADDARG, MAPPED, WEIRD, BLEND, SPLINE, CALLTHROUGH
  }

  enum Sub { NONE, SHIFT_ALL, SHIFT_A, SHIFT_B, ADD, MUL, MIN, MAX,
      ABS, SQUARE, CUBE, HALF_NEG, QUARTER_NEG, SQUEEZE }

  static final class Plan {
    Object markerType;   // non-null: the (Enum type, wrapped) marker shape; this is its enum constant
    Kind kind = Kind.UNKNOWN;
    Sub sub = Sub.NONE;
    DensityFunction[] children = new DensityFunction[0];
    double[] dbl = new double[0];
    int[] ints = new int[0];
    Object holder;       // NoiseHolder
    Object mapperFn;     // fastutil Double2DoubleFunction (WeirdScaledSampler)
    DensityFunction self;
    SplineData splineData;
    java.util.List<DensityFunction> splineCoords = List.of();
  }

  /** Extracted CubicSpline tree (Multipoint nodes + constant leaves). values[] elements are
   *  Float (constant spline), SplineData (nested multipoint), or a stock CubicSpline object
   *  evaluated by calling apply(Point) — the fall-back for shapes not extracted. coordFn is
   *  this multipoint's coordinate density function; coordSlot is its compiled temp slot,
   *  assigned at build time (during classify probes it indexes a scratch coordinate array). */
  public static final class SplineData {
    public float[] locations;
    public float[] derivatives;
    public Object[] values;
    public DensityFunction coordFn;
    public int coordSlot = -1;
    public Float constant;       // non-null only for a root constant spline
    public Object callthrough;   // non-null: evaluate this stock spline via apply(Point)
  }

  /** Stock CubicSpline$Multipoint.apply, float-for-float (Hermite in float, interval by
   *  last location <= coordinate, linearExtend outside). Called by generated segments. */
  public static float evalSplineF(Object data, DensityFunction.FunctionContext ctx, double[] t) {
    SplineData sd = (SplineData) data;
    if (sd.callthrough != null) return splineApply(sd.callthrough, ctx);
    if (sd.constant != null) return sd.constant;
    return evalMultipoint(sd, ctx, t);
  }

  private static float evalMultipoint(SplineData sd, DensityFunction.FunctionContext ctx, double[] t) {
    float f = (float) t[sd.coordSlot];
    float[] locs = sd.locations;
    int lo = 0, n = locs.length;
    while (n > 0) {               // Mth.binarySearch(0, length, i -> f < locs[i]), NaN included
      int half = n / 2, mid = lo + half;
      if (f < locs[mid]) n = half; else { lo = mid + 1; n -= half + 1; }
    }
    int idx = lo - 1, last = locs.length - 1;
    if (idx < 0) return linearExtend(f, locs[0], evalSplineValue(sd.values[0], ctx, t), sd.derivatives[0]);
    if (idx == last) return linearExtend(f, locs[last], evalSplineValue(sd.values[last], ctx, t), sd.derivatives[last]);
    float x0 = locs[idx], x1 = locs[idx + 1];
    float tt = (f - x0) / (x1 - x0);
    float v0 = evalSplineValue(sd.values[idx], ctx, t);
    float v1 = evalSplineValue(sd.values[idx + 1], ctx, t);
    float d0 = sd.derivatives[idx], d1 = sd.derivatives[idx + 1];
    float a = d0 * (x1 - x0) - (v1 - v0);
    float b = -d1 * (x1 - x0) + (v1 - v0);
    return Mth.lerp(tt, v0, v1) + (tt * (1.0f - tt)) * Mth.lerp(tt, a, b);
  }

  private static float linearExtend(float f, float loc, float value, float derivative) {
    if (derivative == 0.0f) return value;
    return value + derivative * (f - loc);
  }

  private static float evalSplineValue(Object v, DensityFunction.FunctionContext ctx, double[] t) {
    if (v instanceof Float fv) return fv;
    if (v instanceof SplineData sd) return evalMultipoint(sd, ctx, t);
    return splineApply(v, ctx);
  }

  @SuppressWarnings({"unchecked", "rawtypes"})
  private static float splineApply(Object spline, DensityFunction.FunctionContext ctx) {
    net.minecraft.util.CubicSpline cs = (net.minecraft.util.CubicSpline) spline;
    return cs.apply(new net.minecraft.world.level.levelgen.DensityFunctions.Spline.Point(ctx));
  }

  /** Extract a SplineData tree by shape (record component types); null if the shape
   *  is not a multipoint/constant spline tree over DensityFunction coordinates. */
  private static SplineData extractSpline(Object spline, IdentityHashMap<DensityFunction, Boolean> coordSet,
                                          List<DensityFunction> coordList, List<SplineData> allData) {
    Class<?> cls = spline.getClass();
    if (!cls.isRecord()) return null;
    RecordComponent[] comps = cls.getRecordComponents();
    // constant leaf: one float component
    if (comps.length == 1 && comps[0].getType() == float.class) {
      SplineData sd = new SplineData();
      sd.constant = ((Number) compVal(spline, comps[0])).floatValue();
      return sd;
    }
    // Multipoint, by component types (never names): one coordinate object, one List of
    // nested splines, two float[] (locations and derivatives), any number of plain floats
    // (bounds). Which float[] is which: locations are strictly ascending (the binary search
    // needs it); when both are, declaration order. A wrong reading cannot survive, because
    // the caller accepts the extraction only if it reproduces the spline's own apply bit
    // for bit at every probe.
    RecordComponent coordC = null, listC = null, arrA = null, arrB = null;
    for (RecordComponent rc : comps) {
      Class<?> t = rc.getType();
      if (t == float.class) continue;
      if (t == float[].class) {
        if (arrA == null) arrA = rc; else if (arrB == null) arrB = rc; else return null;
      } else if (List.class.isAssignableFrom(t)) {
        if (listC != null) return null;
        listC = rc;
      } else {
        if (coordC != null) return null;
        coordC = rc;
      }
    }
    if (coordC == null || listC == null || arrA == null || arrB == null) return null;
    DensityFunction coordFn = extractCoordinate(compVal(spline, coordC));
    if (coordFn == null) return null;
    float[] a = (float[]) compVal(spline, arrA), b = (float[]) compVal(spline, arrB);
    @SuppressWarnings("unchecked") List<Object> vals = (List<Object>) compVal(spline, listC);
    if (a == null || b == null || vals == null || vals.isEmpty() || vals.size() != a.length || b.length != a.length) return null;
    boolean swap = strictlyAscending(b) && !strictlyAscending(a);
    float[] locs = swap ? b : a, ders = swap ? a : b;
    if (!strictlyAscending(locs)) return null;
    SplineData sd = new SplineData();
    sd.locations = locs; sd.derivatives = ders; sd.coordFn = coordFn;
    sd.values = new Object[vals.size()];
    if (coordSet.put(coordFn, Boolean.TRUE) == null) coordList.add(coordFn);
    allData.add(sd);
    for (int i = 0; i < vals.size(); i++) {
      Object v = vals.get(i);
      SplineData sub = extractSpline(v, coordSet, coordList, allData);
      sd.values[i] = sub != null ? (sub.constant != null && sub.locations == null ? sub.constant : sub) : v;
    }
    return sd;
  }

  private static boolean strictlyAscending(float[] xs) {
    for (int i = 1; i < xs.length; i++) if (!(xs[i - 1] < xs[i])) return false;
    return true;
  }

  private static DensityFunction extractCoordinate(Object coordObj) {
    if (coordObj == null || !coordObj.getClass().isRecord()) return null;
    RecordComponent[] comps = coordObj.getClass().getRecordComponents();
    if (comps.length != 1 || !Holder.class.isAssignableFrom(comps[0].getType())) return null;
    Object held = ((Holder<?>) compVal(coordObj, comps[0])).value();
    return held instanceof DensityFunction df ? df : null;
  }

  static Class<?> noiseHolderClass;
  private static Class<?> cubicSplineClass;

  private static void initClasses(ClassLoader cl) {
    try {
      if (noiseHolderClass == null) noiseHolderClass = Class.forName(
          "net.minecraft.world.level.levelgen.DensityFunction$NoiseHolder", false, cl);
      if (cubicSplineClass == null) cubicSplineClass = Class.forName("net.minecraft.util.CubicSpline", false, cl);
    } catch (ReflectiveOperationException e) { throw new RuntimeException(e); }
  }

  static Object compVal(Object node, RecordComponent rc) {
    try {
      Method acc = rc.getAccessor();
      acc.setAccessible(true); // several node records are package-private classes
      return acc.invoke(node);
    } catch (IllegalAccessException | InvocationTargetException e) { throw new RuntimeException(e); }
  }

  private static double num(Object o) { return ((Number) o).doubleValue(); }

  static boolean bitsEq(double a, double b) {
    return Double.doubleToLongBits(a) == Double.doubleToLongBits(b);
  }

  private static double stock(DensityFunction fn, DensityFunction.FunctionContext ctx) { return fn.compute(ctx); }

  /** Shape-classify a node; verify the winning candidate formula by probing stock compute(). */
  // Candidate-viability helpers: a recogniser scans STREAM once, recording every
  // candidate formula's prediction per context and which candidates stay viable
  // (bit-match the node's own compute everywhere). A unique viable candidate is
  // accepted only with >=3 contexts where its prediction differs from *every* rival;
  // several viable candidates are accepted only if they provably agree over the
  // children's stock bounds (sampled grid). Anything else calls through.
  private static final Sub[] AP2_SUBS = {Sub.ADD, Sub.MUL, Sub.MIN, Sub.MAX};
  private static final Sub[] MAPPED_SUBS = {Sub.ABS, Sub.SQUARE, Sub.CUBE, Sub.HALF_NEG, Sub.QUARTER_NEG, Sub.SQUEEZE};

  private static int countTrue(boolean[] v) { int c = 0; for (boolean b : v) if (b) c++; return c; }

  private static int firstTrue(boolean[] v) { for (int i = 0; i < v.length; i++) if (v[i]) return i; return -1; }

  /** Contexts where cand's prediction differs from at least one rival. A unique viable
   *  candidate differs from each rival somewhere by construction (the rival mismatched
   *  the node there); this counts total separating contexts as a strength check. */
  private static int discriminating(double[][] preds, int cand) {
    int c = 0;
    for (double[] row : preds) {
      for (int k = 0; k < row.length; k++)
        if (k != cand && !bitsEq(row[cand], row[k])) { c++; break; }
    }
    return c;
  }

  private static int pickUnique(double[][] preds, boolean[] viable) {
    if (countTrue(viable) != 1) return -1;
    int c = firstTrue(viable);
    return discriminating(preds, c) >= 3 ? c : -1;
  }

  private static double[] linspace(double lo, double hi, int n) {
    if (!Double.isFinite(lo) || !Double.isFinite(hi)) return null;
    double[] out = new double[n];
    for (int i = 0; i < n; i++) out[i] = n == 1 ? lo : lo + (hi - lo) * i / (n - 1);
    return out;
  }

  private static double ap2Pred(int k, double av, double bv, double bMin, double bMax) {
    return switch (k) {
      case 0 -> av + bv;
      case 1 -> av == 0.0d ? 0.0d : av * bv;
      case 2 -> !(av >= bMin) ? av : Math.min(av, bv); // stock dcmpl: NaN returns av
      default -> av > bMax ? av : Math.max(av, bv);
    };
  }

  static Plan classify(DensityFunction node) {
    Plan p = new Plan();
    p.self = node;
    Class<?> cls = node.getClass();
    initClasses(cls.getClassLoader());
    if (!cls.isRecord()) { p.kind = Kind.CALLTHROUGH; return p; }
    RecordComponent[] comps = cls.getRecordComponents();
    Object[] vals = new Object[comps.length];
    for (int i = 0; i < comps.length; i++) vals[i] = compVal(node, comps[i]);
    Class<?>[] types = new Class<?>[comps.length];
    for (int i = 0; i < comps.length; i++) types[i] = comps[i].getType();

    // HolderHolder shape: one Holder component, computing as the held function.
    if (comps.length == 1 && Holder.class.isAssignableFrom(types[0])) {
      Object held = ((Holder<?>) vals[0]).value();
      if (held instanceof DensityFunction child) {
        p.kind = Kind.ALIAS; p.children = new DensityFunction[]{child};
        return p;
      }
      p.kind = Kind.CALLTHROUGH; return p;
    }
    // Marker shape: (Enum type, DensityFunction wrapped), computing as wrapped.
    if (comps.length == 2 && types[0].isEnum() && DensityFunction.class.isAssignableFrom(types[1])) {
      DensityFunction in = (DensityFunction) vals[1];
      for (DensityFunction.SinglePointContext pc : ALL_PROBES)
        if (!bitsEq(stock(node, pc), stock(in, pc))) { p.kind = Kind.CALLTHROUGH; return p; }
      p.kind = Kind.ALIAS; p.children = new DensityFunction[]{in}; p.markerType = vals[0];
      return p;
    }
    // Constant shape: one double component, min==max==value, context-free.
    if (comps.length == 1 && types[0] == double.class) {
      double v = num(vals[0]);
      if (bitsEq(node.minValue(), v) && bitsEq(node.maxValue(), v)) {
        boolean ok = true;
        for (DensityFunction.SinglePointContext pc : ALL_PROBES) if (!bitsEq(stock(node, pc), v)) { ok = false; break; }
        if (ok) { p.kind = Kind.CONST; p.dbl = new double[]{v}; return p; }
      }
      p.kind = Kind.CALLTHROUGH; return p;
    }
    // Shift-noise shape: one NoiseHolder component (Shift / ShiftA / ShiftB by probe).
    if (comps.length == 1 && types[0] == noiseHolderClass) {
      p.holder = vals[0];
      for (Sub s : new Sub[]{Sub.SHIFT_A, Sub.SHIFT_B, Sub.SHIFT_ALL}) {
        if (probeShift(node, p.holder, s)) { p.kind = Kind.SHIFT; p.sub = s; return p; }
      }
      p.kind = Kind.CALLTHROUGH; return p;
    }
    // Single-child wrapper shapes (BlendDensity wraps the whole finalDensity in vanilla):
    // identity wrappers alias; the blender wrapper is emitted as a blender call on the
    // child's value, exactly stock's transform (ctx.getBlender().blendDensity(ctx, v)).
    if (comps.length == 1 && isDf(types[0])) {
      DensityFunction in = (DensityFunction) vals[0];
      boolean identity = true;
      for (DensityFunction.SinglePointContext pc : ALL_PROBES)
        if (!bitsEq(stock(node, pc), stock(in, pc))) { identity = false; break; }
      if (identity) { p.kind = Kind.ALIAS; p.children = new DensityFunction[]{in}; return p; }
      boolean blend = true;
      for (DensityFunction.SinglePointContext pc : ALL_PROBES) {
        double want = pc.getBlender().blendDensity(pc, stock(in, pc));
        if (!bitsEq(stock(node, pc), want)) { blend = false; break; }
      }
      if (blend) { p.kind = Kind.BLEND; p.children = new DensityFunction[]{in}; return p; }
      p.kind = Kind.CALLTHROUGH; return p;
    }
    // Spline shape: one CubicSpline component. Inline the float Hermite evaluation
    // (Multipoint.apply replicated float-for-float in evalSplineF); coordinates are
    // compiled child subgraphs. Any extraction/probe failure calls the node through.
    if (comps.length == 1 && cubicSplineClass.isAssignableFrom(types[0])) {
      IdentityHashMap<DensityFunction, Boolean> coordSet = new IdentityHashMap<>();
      List<DensityFunction> coordList = new ArrayList<>();
      List<SplineData> allData = new ArrayList<>();
      SplineData sd = extractSpline(vals[0], coordSet, coordList, allData);
      if (sd == null) { p.kind = Kind.CALLTHROUGH; return p; }
      // probe: stock value must equal (double) of the inlined float evaluation, with
      // coordinate values taken from stock compute() at the same contexts.
      for (SplineData d : allData) {
        d.coordSlot = -1;
        for (int i = 0; i < coordList.size(); i++) if (coordList.get(i) == d.coordFn) { d.coordSlot = i; break; }
      }
      boolean ok = true;
      for (DensityFunction.SinglePointContext pc : ALL_PROBES) {
        double[] coordVals = new double[coordList.size()];
        for (int i = 0; i < coordList.size(); i++) coordVals[i] = stock(coordList.get(i), pc);
        float want = evalSplineF(sd, pc, coordVals);
        if (!bitsEq(stock(node, pc), (double) want)) { ok = false; break; }
      }
      if (!ok) { p.kind = Kind.CALLTHROUGH; return p; }
      p.kind = Kind.SPLINE; p.splineData = sd;
      p.splineCoords = coordList;
      p.children = coordList.toArray(new DensityFunction[0]);
      return p;
    }
    // Noise shape: (NoiseHolder, xzScale, yScale).
    if (comps.length == 3 && types[0] == noiseHolderClass && types[1] == double.class && types[2] == double.class) {
      p.holder = vals[0]; double xz = num(vals[1]), ys = num(vals[2]);
      for (DensityFunction.SinglePointContext pc : ALL_PROBES) {
        double want = holderGet(p.holder, pc.blockX() * xz, pc.blockY() * ys, pc.blockZ() * xz);
        if (!bitsEq(stock(node, pc), want)) { p.kind = Kind.CALLTHROUGH; return p; }
      }
      p.kind = Kind.NOISE; p.dbl = new double[]{xz, ys}; return p;
    }
    // ShiftedNoise shape: (shiftX, shiftY, shiftZ, xzScale, yScale, NoiseHolder).
    if (comps.length == 6 && isDf(types[0]) && isDf(types[1]) && isDf(types[2])
        && types[3] == double.class && types[4] == double.class && types[5] == noiseHolderClass) {
      p.children = new DensityFunction[]{(DensityFunction) vals[0], (DensityFunction) vals[1], (DensityFunction) vals[2]};
      p.holder = vals[5]; double xz = num(vals[3]), ys = num(vals[4]); p.dbl = new double[]{xz, ys};
      for (DensityFunction.SinglePointContext pc : ALL_PROBES) {
        double want = holderGet(p.holder,
            pc.blockX() * xz + stock(p.children[0], pc),
            pc.blockY() * ys + stock(p.children[1], pc),
            pc.blockZ() * xz + stock(p.children[2], pc));
        if (!bitsEq(stock(node, pc), want)) { p.kind = Kind.CALLTHROUGH; p.children = new DensityFunction[0]; return p; }
      }
      p.kind = Kind.SHIFTED; return p;
    }
    // YClampedGradient shape: (int fromY, int toY, double fromValue, double toValue).
    if (comps.length == 4 && types[0] == int.class && types[1] == int.class
        && types[2] == double.class && types[3] == double.class) {
      int fy = ((Number) vals[0]).intValue(), ty = ((Number) vals[1]).intValue();
      double fv = num(vals[2]), tv = num(vals[3]);
      for (DensityFunction.SinglePointContext pc : ALL_PROBES) {
        double want = Mth.clampedMap(pc.blockY(), fy, ty, fv, tv);
        if (!bitsEq(stock(node, pc), want)) { p.kind = Kind.CALLTHROUGH; return p; }
      }
      p.kind = Kind.YCLAMP; p.ints = new int[]{fy, ty}; p.dbl = new double[]{fv, tv}; return p;
    }
    // RangeChoice shape: (input, minInclusive, maxExclusive, whenInRange, whenOutOfRange).
    if (comps.length == 5 && isDf(types[0]) && types[1] == double.class && types[2] == double.class
        && isDf(types[3]) && isDf(types[4])) {
      DensityFunction in = (DensityFunction) vals[0], whenIn = (DensityFunction) vals[3], whenOut = (DensityFunction) vals[4];
      double lo = num(vals[1]), hi = num(vals[2]);
      for (DensityFunction.SinglePointContext pc : ALL_PROBES) {
        double iv = stock(in, pc);
        double want = (iv >= lo && iv < hi) ? stock(whenIn, pc) : stock(whenOut, pc);
        // stock compares with dcmpl/dcmpg: NaN input picks the out-of-range side.
        if (Double.isNaN(iv)) want = stock(whenOut, pc);
        if (!bitsEq(stock(node, pc), want)) { p.kind = Kind.CALLTHROUGH; return p; }
      }
      p.kind = Kind.RANGE_CHOICE; p.children = new DensityFunction[]{in, whenIn, whenOut};
      p.dbl = new double[]{lo, hi}; return p;
    }
    // Two-argument shape: (Enum op, arg1, arg2, minValue, maxValue). The op is found by
    // probing the four stock formulas, not by reading the enum name.
    if (comps.length == 5 && types[0].isEnum() && isDf(types[1]) && isDf(types[2])
        && types[3] == double.class && types[4] == double.class) {
      DensityFunction a1 = (DensityFunction) vals[1], a2 = (DensityFunction) vals[2];
      double bMin = a2.minValue(), bMax = a2.maxValue();
      double[][] preds = new double[STREAM.length][4];
      boolean[] viable = {true, true, true, true};
      for (int pi = 0; pi < STREAM.length; pi++) {
        DensityFunction.SinglePointContext pc = STREAM[pi];
        double av = stock(a1, pc), bv = stock(a2, pc), actual = stock(node, pc);
        for (int k = 0; k < 4; k++) {
          preds[pi][k] = ap2Pred(k, av, bv, bMin, bMax);
          if (viable[k] && !bitsEq(actual, preds[pi][k])) viable[k] = false;
        }
      }
      int pick = pickUnique(preds, viable);
      if (pick < 0 && countTrue(viable) > 1) {
        double[] sa = linspace(a1.minValue(), a1.maxValue(), 7);
        double[] sb = linspace(bMin, bMax, 7);
        if (sa != null && sb != null) {
          boolean agree = true;
          outer:
          for (double av : sa) for (double bv : sb) {
            double first = 0; boolean seen = false;
            for (int k = 0; k < 4; k++) if (viable[k]) {
              double v = ap2Pred(k, av, bv, bMin, bMax);
              if (!seen) { first = v; seen = true; }
              else if (!bitsEq(first, v)) { agree = false; break outer; }
            }
          }
          if (agree) pick = firstTrue(viable);
        }
      }
      if (pick >= 0) {
        p.kind = Kind.AP2; p.sub = AP2_SUBS[pick]; p.children = new DensityFunction[]{a1, a2};
        p.dbl = new double[]{num(vals[3]), num(vals[4])}; return p;
      }
      if (DEBUG_REJECTS) {
        StringBuilder sb = new StringBuilder("AP2 viable=");
        for (int k = 0; k < 4; k++) sb.append(AP2_SUBS[k]).append(':').append(viable[k]).append("(disc=").append(discriminating(preds, k)).append(") ");
        sb.append("a1=").append(a1.getClass().getSimpleName()).append(" a2=").append(a2.getClass().getSimpleName());
        reject(sb.toString(), node);
      }
      p.kind = Kind.CALLTHROUGH; return p;
    }
    // MulOrAdd shape: (Enum, input, min, max, argument) — argument found by probing each
    // double component as the mul/add constant (candidates: 3 doubles x {mul, add}).
    if (comps.length == 5 && types[0].isEnum() && isDf(types[1])
        && types[2] == double.class && types[3] == double.class && types[4] == double.class) {
      DensityFunction in = (DensityFunction) vals[1];
      double[] args = {num(vals[2]), num(vals[3]), num(vals[4])};
      double[][] preds = new double[STREAM.length][6];
      boolean[] viable = new boolean[6];
      java.util.Arrays.fill(viable, true);
      for (int pi = 0; pi < STREAM.length; pi++) {
        DensityFunction.SinglePointContext pc = STREAM[pi];
        double iv = stock(in, pc), actual = stock(node, pc);
        for (int k = 0; k < 6; k++) {
          double arg = args[k / 2];
          preds[pi][k] = k % 2 == 0 ? iv * arg : iv + arg;
          if (viable[k] && !bitsEq(actual, preds[pi][k])) viable[k] = false;
        }
      }
      int pick = pickUnique(preds, viable);
      if (pick < 0 && countTrue(viable) > 1) {
        double[] samples = linspace(in.minValue(), in.maxValue(), 17);
        if (samples != null) {
          boolean agree = true;
          for (double iv : samples) {
            double first = 0; boolean seen = false;
            for (int k = 0; k < 6; k++) if (viable[k]) {
              double v = k % 2 == 0 ? iv * args[k / 2] : iv + args[k / 2];
              if (!seen) { first = v; seen = true; }
              else if (!bitsEq(first, v)) { agree = false; break; }
            }
            if (!agree) break;
          }
          if (agree) pick = firstTrue(viable);
        }
      }
      if (pick >= 0) {
        p.kind = pick % 2 == 0 ? Kind.MULARG : Kind.ADDARG;
        p.children = new DensityFunction[]{in};
        p.dbl = new double[]{args[pick / 2], num(vals[2]), num(vals[3])};
        return p;
      }
      reject("MULORADD shape matched but no candidate viable/discriminated", node);
      p.kind = Kind.CALLTHROUGH; return p;
    }
    // Mapped shape: (Enum type, input, minValue, maxValue) — formula found by probing
    // the six stock pure transforms.
    if (comps.length == 4 && types[0].isEnum() && isDf(types[1])
        && types[2] == double.class && types[3] == double.class) {
      DensityFunction in = (DensityFunction) vals[1];
      double[][] preds = new double[STREAM.length][6];
      boolean[] viable = new boolean[6];
      java.util.Arrays.fill(viable, true);
      for (int pi = 0; pi < STREAM.length; pi++) {
        DensityFunction.SinglePointContext pc = STREAM[pi];
        double iv = stock(in, pc), actual = stock(node, pc);
        for (int k = 0; k < 6; k++) {
          preds[pi][k] = mapped(MAPPED_SUBS[k], iv);
          if (viable[k] && !bitsEq(actual, preds[pi][k])) viable[k] = false;
        }
      }
      int pick = pickUnique(preds, viable);
      if (pick < 0 && countTrue(viable) > 1) {
        double[] samples = linspace(in.minValue(), in.maxValue(), 17);
        if (samples != null) {
          boolean agree = true;
          for (double iv : samples) {
            double first = 0; boolean seen = false;
            for (int k = 0; k < 6; k++) if (viable[k]) {
              double v = mapped(MAPPED_SUBS[k], iv);
              if (!seen) { first = v; seen = true; }
              else if (!bitsEq(first, v)) { agree = false; break; }
            }
            if (!agree) break;
          }
          if (agree) pick = firstTrue(viable);
        }
      }
      if (pick >= 0) {
        p.kind = Kind.MAPPED; p.sub = MAPPED_SUBS[pick]; p.children = new DensityFunction[]{in}; return p;
      }
      reject("MAPPED shape matched but no formula viable/discriminated", node);
      p.kind = Kind.CALLTHROUGH; return p;
    }
    // Clamp shape: (input, min, max) as a PureTransformer — found by probing both orders.
    if (comps.length == 3 && isDf(types[0]) && types[1] == double.class && types[2] == double.class) {
      DensityFunction in = (DensityFunction) vals[0];
      double[] bounds2 = {num(vals[1]), num(vals[2])};
      double[][] preds = new double[STREAM.length][2];
      boolean[] viable = {true, true};
      for (int pi = 0; pi < STREAM.length; pi++) {
        DensityFunction.SinglePointContext pc = STREAM[pi];
        double iv = stock(in, pc), actual = stock(node, pc);
        preds[pi][0] = Mth.clamp(iv, bounds2[0], bounds2[1]);
        preds[pi][1] = Mth.clamp(iv, bounds2[1], bounds2[0]);
        if (viable[0] && !bitsEq(actual, preds[pi][0])) viable[0] = false;
        if (viable[1] && !bitsEq(actual, preds[pi][1])) viable[1] = false;
      }
      int pick = pickUnique(preds, viable);
      if (pick < 0 && countTrue(viable) > 1) {
        double[] samples = linspace(in.minValue(), in.maxValue(), 17);
        if (samples != null) {
          boolean agree = true;
          for (double iv : samples)
            if (!bitsEq(Mth.clamp(iv, bounds2[0], bounds2[1]), Mth.clamp(iv, bounds2[1], bounds2[0]))) { agree = false; break; }
          if (agree) pick = 0;
        }
      }
      if (pick >= 0) {
        p.kind = Kind.CLAMP; p.children = new DensityFunction[]{in};
        p.dbl = new double[]{bounds2[pick], bounds2[1 - pick]}; return p;
      }
      reject("CLAMP shape matched but no order viable/discriminated", node);
      p.kind = Kind.CALLTHROUGH; return p;
    }

    // WeirdScaledSampler shape: (input, NoiseHolder, enum with a fastutil mapper field).
    if (comps.length == 3 && isDf(types[0]) && types[1] == noiseHolderClass && types[2].isEnum()) {
      Object fn = fastutilMapper(vals[2]);
      if (fn != null) {
        DensityFunction in = (DensityFunction) vals[0];
        boolean ok = true;
        for (DensityFunction.SinglePointContext pc : ALL_PROBES) {
          double iv = stock(in, pc);
          double d = mapperGet(fn, iv);
          // stock: scaled * abs(noise.getValue(x/scaled, y/scaled, z/scaled))
          double want = d * Math.abs(holderGet(vals[1], pc.blockX() / d, pc.blockY() / d, pc.blockZ() / d));
          if (!bitsEq(stock(node, pc), want)) { ok = false; break; }
        }
        if (ok) {
          p.kind = Kind.WEIRD; p.children = new DensityFunction[]{in};
          p.holder = vals[1]; p.mapperFn = fn; return p;
        }
      }
      p.kind = Kind.CALLTHROUGH; return p;
    }
    p.kind = Kind.CALLTHROUGH;
    return p;
  }

  private static boolean isDf(Class<?> t) { return DensityFunction.class.isAssignableFrom(t); }

  private static boolean probeShift(DensityFunction node, Object holder, Sub s) {
    for (DensityFunction.SinglePointContext pc : ALL_PROBES) {
      double a = s == Sub.SHIFT_B ? pc.blockZ() : pc.blockX();
      double b = s == Sub.SHIFT_A ? 0.0d : (s == Sub.SHIFT_B ? pc.blockX() : pc.blockY());
      double c = s == Sub.SHIFT_B ? 0.0d : pc.blockZ();
      double want = holderGet(holder, a * 0.25d, b * 0.25d, c * 0.25d) * 4.0d;
      if (!bitsEq(stock(node, pc), want)) return false;
    }
    return true;
  }

  private static double mapped(Sub s, double v) {
    return switch (s) {
      case ABS -> Math.abs(v);
      case SQUARE -> v * v;
      case CUBE -> v * v * v;
      case HALF_NEG -> v > 0.0d ? v : v * 0.5d;
      case QUARTER_NEG -> v > 0.0d ? v : v * 0.25d;
      case SQUEEZE -> { double c = Mth.clamp(v, -1.0d, 1.0d); yield c / 2.0d - (c * c * c) / 24.0d; }
      default -> throw new IllegalStateException("not a mapped sub: " + s);
    };
  }

  private static double holderGet(Object holder, double x, double y, double z) {
    // classify() already verified the component type is exactly DensityFunction.NoiseHolder.
    return ((DensityFunction.NoiseHolder) holder).getValue(x, y, z);
  }

  private static Object fastutilMapper(Object enumVal) {
    for (java.lang.reflect.Field f : enumVal.getClass().getDeclaredFields()) {
      if (f.getType().getName().equals("it.unimi.dsi.fastutil.doubles.Double2DoubleFunction")) {
        try { f.setAccessible(true); return f.get(enumVal); }
        catch (IllegalAccessException e) { throw new RuntimeException(e); }
      }
    }
    return null;
  }

  private static double mapperGet(Object fn, double v) {
    return ((it.unimi.dsi.fastutil.doubles.Double2DoubleFunction) fn).get(v);
  }

  /** Diagnostic: compiled children of a node (empty for call-throughs), for mismatch walks. */
  public static DensityFunction[] debugChildren(DensityFunction n) {
    Plan p = classify(n);
    return p.kind == Kind.CALLTHROUGH ? new DensityFunction[0] : p.children;
  }

  public static String debugKind(DensityFunction n) { return classify(n).kind.name(); }

  // ---------------------------------------------------------------- bounds

  private static double dn(double v) { return Double.isFinite(v) ? Math.nextDown(v) : v; }
  private static double up(double v) { return Double.isFinite(v) ? Math.nextUp(v) : v; }

  private static double[] stockBounds(DensityFunction n) {
    return new double[]{dn(n.minValue()), up(n.maxValue())};
  }

  private static double[] intersect(double[] rule, double[] stock) {
    if (rule == null) return stock;
    double lo = Math.max(rule[0], stock[0]), hi = Math.min(rule[1], stock[1]);
    if (lo > hi) return stock; // inconsistent claims: trust neither rule, keep stock outward
    return new double[]{lo, hi};
  }

  private static double[] hull(double[] a, double[] b) {
    return new double[]{dn(Math.min(a[0], b[0])), up(Math.max(a[1], b[1]))};
  }

  // ---------------------------------------------------------------- instructions

  private enum Op {
    CONST, ADD, MUL, AP2_MIN, AP2_MAX, AP2_MUL, NOISE, SHIFT, SHIFTED, YCLAMP,
    RANGE_SELECT, CLAMP, MULARG, ADDARG, MAP_ABS, MAP_SQUARE, MAP_CUBE, MAP_HALF_NEG,
    MAP_QUARTER_NEG, MAP_SQUEEZE, WEIRD, BLEND, SPLINE, CALL
  }

  private static final class Instr {
    Op op; int slot; int a = -1, b = -1, c = -1;
    double d1, d2, d3; int ref = -1, ref2 = -1; Sub sub = Sub.NONE; int[] ints;
  }

  private static final class Compiler {
    private final DensityFunction root;
    private final IdentityHashMap<DensityFunction, Plan> plans = new IdentityHashMap<>();
    private final IdentityHashMap<DensityFunction, double[]> bounds = new IdentityHashMap<>();
    private final IdentityHashMap<DensityFunction, Integer> slots = new IdentityHashMap<>();
    private final IdentityHashMap<Object, Integer> refIds = new IdentityHashMap<>();
    private final List<Object> refs = new ArrayList<>();
    private final List<Instr> instrs = new ArrayList<>();
    private final List<Double> slotConst = new ArrayList<>(); // null unless compile-time constant
    private final IdentityHashMap<DensityFunction, Boolean> emitted = new IdentityHashMap<>();
    private final Result res = new Result();
    private int rootSlot;

    Compiler(DensityFunction root) { this.root = root; }

    private Plan plan(DensityFunction n) {
      Plan p = plans.get(n);
      if (p == null) {
        p = classify(n);
        if (p.kind.name().equals(BISECT)) { // diagnostic bisection only
          p.kind = Kind.CALLTHROUGH; p.children = new DensityFunction[0];
        }
        plans.put(n, p);
      }
      return p;
    }

    private int ref(Object o) {
      Integer i = refIds.get(o);
      if (i == null) { i = refs.size(); refs.add(o); refIds.put(o, i); }
      return i;
    }

    private int newSlot(Double konst) {
      int s = slotConst.size();
      slotConst.add(konst);
      return s;
    }

    private double[] boundsOf(DensityFunction n) {
      double[] b = bounds.get(n);
      if (b != null) return b;
      Plan p = plan(n);
      double[] stock = stockBounds(n);
      double[] rule = null;
      switch (p.kind) {
        case CONST -> rule = new double[]{p.dbl[0], p.dbl[0]};
        case ALIAS -> rule = boundsOf(p.children[0]);
        case SHIFTED -> { /* stock only */ }
        case AP2 -> {
          double[] x = boundsOf(p.children[0]), y = boundsOf(p.children[1]);
          rule = switch (p.sub) {
            case ADD -> new double[]{dn(dn(x[0] + y[0])), up(up(x[1] + y[1]))};
            case MUL -> mulBounds(x, y);
            case MIN -> new double[]{dn(Math.min(x[0], y[0])), up(Math.min(x[1], y[1]))};
            default -> new double[]{dn(Math.max(x[0], y[0])), up(Math.max(x[1], y[1]))};
          };
        }
        case RANGE_CHOICE -> rule = hull(boundsOf(p.children[1]), boundsOf(p.children[2]));
        case CLAMP -> rule = new double[]{
            dn(Mth.clamp(boundsOf(p.children[0])[0], p.dbl[0], p.dbl[1])),
            up(Mth.clamp(boundsOf(p.children[0])[1], p.dbl[0], p.dbl[1]))};
        case MULARG -> {
          double[] x = boundsOf(p.children[0]);
          rule = mulBounds(x, new double[]{p.dbl[0], p.dbl[0]});
        }
        case ADDARG -> {
          double[] x = boundsOf(p.children[0]);
          rule = new double[]{dn(x[0] + p.dbl[0]), up(x[1] + p.dbl[0])};
        }
        case MAPPED -> rule = mappedBounds(p.sub, boundsOf(p.children[0]));
        default -> { }
      }
      b = intersect(rule, stock);
      bounds.put(n, b);
      return b;
    }

    private static double[] mulBounds(double[] x, double[] y) {
      double lo = Math.min(Math.min(x[0] * y[0], x[0] * y[1]), Math.min(x[1] * y[0], x[1] * y[1]));
      double hi = Math.max(Math.max(x[0] * y[0], x[0] * y[1]), Math.max(x[1] * y[0], x[1] * y[1]));
      return new double[]{dn(lo), up(hi)};
    }

    private static double[] mappedBounds(Sub s, double[] x) {
      double lo = x[0], hi = x[1];
      return switch (s) {
        case ABS -> new double[]{dn(lo <= 0 && 0 <= hi ? 0.0d : Math.min(Math.abs(lo), Math.abs(hi))),
            up(Math.max(Math.abs(lo), Math.abs(hi)))};
        case SQUARE -> new double[]{dn(lo <= 0 && 0 <= hi ? 0.0d : Math.min(lo * lo, hi * hi)),
            up(Math.max(lo * lo, hi * hi))};
        case CUBE -> new double[]{dn(lo * lo * lo), up(hi * hi * hi)};
        case HALF_NEG -> new double[]{dn(mapped(Sub.HALF_NEG, lo)), up(mapped(Sub.HALF_NEG, hi))};
        case QUARTER_NEG -> new double[]{dn(mapped(Sub.QUARTER_NEG, lo)), up(mapped(Sub.QUARTER_NEG, hi))};
        case SQUEEZE -> new double[]{dn(mapped(Sub.SQUEEZE, lo)), up(mapped(Sub.SQUEEZE, hi))};
        default -> new double[]{lo, hi};
      };
    }

    /** Distinct node identities reachable from n following compiled children (call-throughs are leaves). */
    private int subtreeDistinct(DensityFunction n, IdentityHashMap<DensityFunction, Boolean> seen) {
      if (seen.put(n, Boolean.TRUE) != null) return 0;
      int count = 1;
      for (DensityFunction ch : plan(n).children) count += subtreeDistinct(ch, seen);
      return count;
    }

    private int build(DensityFunction n) {
      Integer slot = slots.get(n);
      if (slot != null) return slot;
      Plan p = plan(n);
      res.byKind.merge(p.kind.name(), 1, Integer::sum);

      // --- range pruning decided before emitting the dead side ---
      if (DEBUG_REJECTS && p.kind == Kind.RANGE_CHOICE) {
        double[] in = boundsOf(p.children[0]);
        reject("RANGE_CHOICE input bounds=[" + in[0] + "," + in[1] + "] range=[" + p.dbl[0] + "," + p.dbl[1] + ")", n);
      }
      if (DEBUG_REJECTS && p.kind == Kind.AP2 && (p.sub == Sub.MIN || p.sub == Sub.MAX)) {
        reject("AP2 " + p.sub + " aBounds=" + java.util.Arrays.toString(boundsOf(p.children[0]))
            + " bBounds=" + java.util.Arrays.toString(boundsOf(p.children[1])), n);
      }
      if (DEBUG_REJECTS && p.kind == Kind.CLAMP) {
        reject("CLAMP child bounds=" + java.util.Arrays.toString(boundsOf(p.children[0])) + " clamp=[" + p.dbl[0] + "," + p.dbl[1] + "]", n);
      }
      if (!NOPRUNE && p.kind == Kind.RANGE_CHOICE) {
        double[] in = boundsOf(p.children[0]);
        boolean finite = Double.isFinite(in[0]) && Double.isFinite(in[1]);
        if (finite && in[0] >= p.dbl[0] && in[1] < p.dbl[1]) { res.prunesRange++; return pruneTo(n, p.children[1]); }
        if (finite && (in[1] < p.dbl[0] || in[0] >= p.dbl[1])) { res.prunesRange++; return pruneTo(n, p.children[2]); }
      }
      if (!NOPRUNE && p.kind == Kind.AP2 && (p.sub == Sub.MIN || p.sub == Sub.MAX)) {
        double[] x = boundsOf(p.children[0]), y = boundsOf(p.children[1]);
        boolean finite = Double.isFinite(x[0]) && Double.isFinite(x[1]) && Double.isFinite(y[0]) && Double.isFinite(y[1]);
        if (finite) {
          if (p.sub == Sub.MIN && x[1] < y[0]) { res.prunesMinMax++; return pruneTo(n, p.children[0]); }
          if (p.sub == Sub.MIN && y[1] < x[0]) { res.prunesMinMax++; return pruneTo(n, p.children[1]); }
          if (p.sub == Sub.MAX && x[0] > y[1]) { res.prunesMinMax++; return pruneTo(n, p.children[0]); }
          if (p.sub == Sub.MAX && y[0] > x[1]) { res.prunesMinMax++; return pruneTo(n, p.children[1]); }
        }
      }
      if (!NOPRUNE && p.kind == Kind.CLAMP) {
        double[] x = boundsOf(p.children[0]);
        if (Double.isFinite(x[0]) && Double.isFinite(x[1])) {
          if (x[1] <= p.dbl[0]) { res.prunesClamp++; return constSlot(n, p.dbl[0]); }
          if (x[0] >= p.dbl[1]) { res.prunesClamp++; return constSlot(n, p.dbl[1]); }
        }
      }

      int out;
      Instr in = new Instr();
      switch (p.kind) {
        case CONST -> { emitted.put(n, Boolean.TRUE); return constSlot(n, p.dbl[0]); }
        case ALIAS -> {
          int cs = build(p.children[0]);
          slots.put(n, cs);
          emitted.put(n, Boolean.TRUE);
          return cs;
        }
        case CALLTHROUGH -> {
          out = newSlot(null);
          in.op = Op.CALL; in.slot = out; in.ref = ref(n);
          instrs.add(in);
          res.nodesCalledThrough++;
          res.calledThroughTypes.merge(n.getClass().getSimpleName(), 1, Integer::sum);
        }
        case NOISE -> {
          out = newSlot(null);
          in.op = Op.NOISE; in.slot = out; in.ref = ref(p.holder); in.d1 = p.dbl[0]; in.d2 = p.dbl[1];
          instrs.add(in);
        }
        case SHIFT -> {
          out = newSlot(null);
          in.op = Op.SHIFT; in.slot = out; in.ref = ref(p.holder); in.sub = p.sub;
          instrs.add(in);
        }
        case SHIFTED -> {
          int sx = build(p.children[0]), sy = build(p.children[1]), sz = build(p.children[2]);
          out = newSlot(null);
          in.op = Op.SHIFTED; in.slot = out; in.a = sx; in.b = sy; in.c = sz;
          in.ref = ref(p.holder); in.d1 = p.dbl[0]; in.d2 = p.dbl[1];
          instrs.add(in);
        }
        case YCLAMP -> {
          out = newSlot(null);
          in.op = Op.YCLAMP; in.slot = out;
          in.ints = p.ints; in.d1 = p.dbl[0]; in.d2 = p.dbl[1];
          instrs.add(in);
        }
        case AP2 -> {
          int a = build(p.children[0]), b = build(p.children[1]);
          Double ca = slotConst.get(a), cb = slotConst.get(b);
          if (ca != null && cb != null) {
            double v = switch (p.sub) {
              case ADD -> ca + cb;
              case MUL -> ca == 0.0d ? 0.0d : ca * cb;
              case MIN -> !(ca >= p.children[1].minValue()) ? ca : Math.min(ca, cb);
              default -> ca > p.children[1].maxValue() ? ca : Math.max(ca, cb);
            };
            emitted.put(n, Boolean.TRUE);
            return constSlot(n, v);
          }
          out = newSlot(null);
          in.slot = out; in.a = a; in.b = b;
          switch (p.sub) {
            case ADD -> in.op = Op.ADD;
            case MUL -> in.op = Op.AP2_MUL;
            case MIN -> { in.op = Op.AP2_MIN; in.d1 = p.children[1].minValue(); }
            default -> { in.op = Op.AP2_MAX; in.d1 = p.children[1].maxValue(); }
          }
          instrs.add(in);
        }
        case RANGE_CHOICE -> {
          int iv = build(p.children[0]), wi = build(p.children[1]), wo = build(p.children[2]);
          out = newSlot(null);
          in.op = Op.RANGE_SELECT; in.slot = out; in.a = iv; in.b = wi; in.c = wo;
          in.d1 = p.dbl[0]; in.d2 = p.dbl[1];
          instrs.add(in);
        }
        case CLAMP -> {
          int a = build(p.children[0]);
          Double ca = slotConst.get(a);
          if (ca != null) { emitted.put(n, Boolean.TRUE); return constSlot(n, Mth.clamp(ca, p.dbl[0], p.dbl[1])); }
          out = newSlot(null);
          in.op = Op.CLAMP; in.slot = out; in.a = a; in.d1 = p.dbl[0]; in.d2 = p.dbl[1];
          instrs.add(in);
        }
        case MULARG, ADDARG -> {
          int a = build(p.children[0]);
          Double ca = slotConst.get(a);
          if (ca != null) {
            emitted.put(n, Boolean.TRUE);
            return constSlot(n, p.kind == Kind.MULARG ? ca * p.dbl[0] : ca + p.dbl[0]);
          }
          out = newSlot(null);
          in.op = p.kind == Kind.MULARG ? Op.MULARG : Op.ADDARG;
          in.slot = out; in.a = a; in.d1 = p.dbl[0];
          instrs.add(in);
        }
        case MAPPED -> {
          int a = build(p.children[0]);
          Double ca = slotConst.get(a);
          if (ca != null) { emitted.put(n, Boolean.TRUE); return constSlot(n, mapped(p.sub, ca)); }
          out = newSlot(null); in.slot = out; in.a = a; in.sub = p.sub;
          in.op = switch (p.sub) {
            case ABS -> Op.MAP_ABS; case SQUARE -> Op.MAP_SQUARE; case CUBE -> Op.MAP_CUBE;
            case HALF_NEG -> Op.MAP_HALF_NEG; case QUARTER_NEG -> Op.MAP_QUARTER_NEG;
            default -> Op.MAP_SQUEEZE;
          };
          instrs.add(in);
        }
        case WEIRD -> {
          int a = build(p.children[0]);
          out = newSlot(null);
          in.op = Op.WEIRD; in.slot = out; in.a = a;
          in.ref = ref(p.holder); in.ref2 = ref(p.mapperFn);
          instrs.add(in);
        }
        case BLEND -> {
          int a = build(p.children[0]);
          out = newSlot(null);
          in.op = Op.BLEND; in.slot = out; in.a = a;
          instrs.add(in);
        }
        case SPLINE -> {
          if (p.splineData.constant != null) {
            emitted.put(n, Boolean.TRUE);
            return constSlot(n, (double) p.splineData.constant.floatValue());
          }
          // assign every multipoint in the tree its coordinate's compiled slot
          for (DensityFunction cf : p.splineCoords) build(cf);
          assignSplineSlots(p.splineData, new IdentityHashMap<>());
          out = newSlot(null);
          in.op = Op.SPLINE; in.slot = out; in.ref = ref(p.splineData);
          instrs.add(in);
        }
        default -> throw new IllegalStateException("unhandled kind " + p.kind);
      }
      slots.put(n, out);
      emitted.put(n, Boolean.TRUE);
      return out;
    }

    private void assignSplineSlots(SplineData sd, IdentityHashMap<SplineData, Boolean> seen) {
      if (sd == null || seen.put(sd, Boolean.TRUE) != null) return;
      if (sd.callthrough != null || sd.constant != null) return;
      sd.coordSlot = slots.get(sd.coordFn);
      for (Object v : sd.values) if (v instanceof SplineData sub) assignSplineSlots(sub, seen);
    }

    private int pruneTo(DensityFunction n, DensityFunction child) {
      // nodesPruned is recomputed exactly in run() by counting un-emitted reachable nodes.
      int cs = build(child);
      slots.put(n, cs);
      emitted.put(n, Boolean.TRUE);
      return cs;
    }

    private int constSlot(DensityFunction n, double v) {
      int s = newSlot(v);
      Instr in = new Instr();
      in.op = Op.CONST; in.slot = s; in.d1 = v;
      instrs.add(in);
      slots.put(n, s);
      return s;
    }

    Result run() {
      ref(root); // refs[0] is the root: the generated codec() delegates to it
      rootSlot = build(root);
      res.distinctReachable = subtreeDistinct(root, new IdentityHashMap<>());
      res.nodesCompiled = emitted.size();
      res.instructions = instrs.size();
      res.temps = slotConst.size();
      // nodes evaluated only through a call-through root are not "compiled" instructions;
      // pruned distinct nodes = reachable not emitted and not inside a call-through subtree.
      // Report pruned as counted at prune sites plus un-emitted reachable leaves approximated
      // by the prune-site counter (see pruneTo/ clamp): keep it exact by recomputing:
      IdentityHashMap<DensityFunction, Boolean> unemitted = new IdentityHashMap<>();
      countUnemitted(root, unemitted, new IdentityHashMap<>());
      res.nodesPruned = unemitted.size();
      res.fn = emit(refs.toArray(new Object[0]), slotConst.size(), rootSlot, root);
      res.segments = segmentCount();
      return res;
    }

    private int segmentCount() { return (instrs.size() + SEG_OPS - 1) / SEG_OPS; }

    /** Count distinct reachable nodes that no instruction computes (pruned) — call-through
     *  subtrees count as called through (their root), not pruned; descend only compiled kinds. */
    private void countUnemitted(DensityFunction n, IdentityHashMap<DensityFunction, Boolean> acc,
                                  IdentityHashMap<DensityFunction, Boolean> seen) {
      if (seen.put(n, Boolean.TRUE) != null) return;
      Plan p = plan(n);
      if (p.kind == Kind.CALLTHROUGH) return; // evaluated by its own compute()
      if (!emitted.containsKey(n)) acc.put(n, Boolean.TRUE);
      // For pruned range-choice/ap2 the dead child was never emitted; descend all children.
      for (DensityFunction ch : p.children) countUnemitted(ch, acc, seen);
    }

    private static final int SEG_OPS = 220;

    // ------------------------------------------------------------ ASM emission

    private static String GEN_NAME = "mchyper/density/CompiledRouterGen";
    private static final java.util.concurrent.atomic.AtomicInteger GEN_SEQ = new java.util.concurrent.atomic.AtomicInteger();
    private static final String FN = "Lnet/minecraft/world/level/levelgen/DensityFunction;";
    private static final String CTX = "Lnet/minecraft/world/level/levelgen/DensityFunction$FunctionContext;";
    private static final String NH = "Lnet/minecraft/world/level/levelgen/DensityFunction$NoiseHolder;";
    private static final String D2DF = "Lit/unimi/dsi/fastutil/doubles/Double2DoubleFunction;";

    DensityFunction emit(Object[] refsArr, int temps, int rootSlot, DensityFunction rootNode) {
      GEN_NAME = "mchyper/density/CompiledRouterGen" + GEN_SEQ.incrementAndGet();
      ClassWriter cw = new ClassWriter(ClassWriter.COMPUTE_FRAMES | ClassWriter.COMPUTE_MAXS);
      cw.visit(Opcodes.V17, Opcodes.ACC_PUBLIC | Opcodes.ACC_FINAL, GEN_NAME, null,
          "java/lang/Object", new String[]{"net/minecraft/world/level/levelgen/DensityFunction"});
      cw.visitField(Opcodes.ACC_PRIVATE | Opcodes.ACC_FINAL, "refs", "[Ljava/lang/Object;", null, null);
      cw.visitField(Opcodes.ACC_PRIVATE | Opcodes.ACC_FINAL, "t", "[D", null, null);
      cw.visitField(Opcodes.ACC_PRIVATE, "x", "I", null, null);
      cw.visitField(Opcodes.ACC_PRIVATE, "y", "I", null, null);
      cw.visitField(Opcodes.ACC_PRIVATE, "z", "I", null, null);
      cw.visitField(Opcodes.ACC_PRIVATE, "ctx", CTX, null, null);
      cw.visitField(Opcodes.ACC_PRIVATE | Opcodes.ACC_FINAL, "rootMin", "D", null, null);
      cw.visitField(Opcodes.ACC_PRIVATE | Opcodes.ACC_FINAL, "rootMax", "D", null, null);

      // constructor (Object[] refs, int temps, double min, double max)
      {
        MethodVisitor mv = cw.visitMethod(Opcodes.ACC_PUBLIC, "<init>", "([Ljava/lang/Object;IDD)V", null, null);
        mv.visitCode();
        mv.visitVarInsn(Opcodes.ALOAD, 0);
        mv.visitMethodInsn(Opcodes.INVOKESPECIAL, "java/lang/Object", "<init>", "()V", false);
        mv.visitVarInsn(Opcodes.ALOAD, 0); mv.visitVarInsn(Opcodes.ALOAD, 1);
        mv.visitFieldInsn(Opcodes.PUTFIELD, GEN_NAME, "refs", "[Ljava/lang/Object;");
        mv.visitVarInsn(Opcodes.ALOAD, 0); mv.visitVarInsn(Opcodes.ILOAD, 2);
        mv.visitIntInsn(Opcodes.NEWARRAY, Opcodes.T_DOUBLE);
        mv.visitFieldInsn(Opcodes.PUTFIELD, GEN_NAME, "t", "[D");
        mv.visitVarInsn(Opcodes.ALOAD, 0); mv.visitVarInsn(Opcodes.DLOAD, 3);
        mv.visitFieldInsn(Opcodes.PUTFIELD, GEN_NAME, "rootMin", "D");
        mv.visitVarInsn(Opcodes.ALOAD, 0); mv.visitVarInsn(Opcodes.DLOAD, 5);
        mv.visitFieldInsn(Opcodes.PUTFIELD, GEN_NAME, "rootMax", "D");
        mv.visitInsn(Opcodes.RETURN);
        mv.visitMaxs(0, 0);
        mv.visitEnd();
      }
      // segment methods s0..sK (locals: 0=this, 1-2=scratch double, 3-4=scratch2/c)
      int segs = segmentCount();
      for (int s = 0; s < segs; s++) {
        MethodVisitor mv = cw.visitMethod(Opcodes.ACC_PRIVATE, "s" + s, "()V", null, null);
        mv.visitCode();
        int from = s * SEG_OPS, to = Math.min(instrs.size(), from + SEG_OPS);
        for (int i = from; i < to; i++) emitInstr(mv, instrs.get(i));
        mv.visitInsn(Opcodes.RETURN);
        mv.visitMaxs(0, 0);
        mv.visitEnd();
      }
      // compute(ctx)
      {
        MethodVisitor mv = cw.visitMethod(Opcodes.ACC_PUBLIC, "compute", "(" + CTX + ")D", null, null);
        mv.visitCode();
        mv.visitVarInsn(Opcodes.ALOAD, 0); mv.visitVarInsn(Opcodes.ALOAD, 1);
        mv.visitFieldInsn(Opcodes.PUTFIELD, GEN_NAME, "ctx", CTX);
        for (String f : new String[]{"x", "y", "z"}) {
          mv.visitVarInsn(Opcodes.ALOAD, 0); mv.visitVarInsn(Opcodes.ALOAD, 1);
          mv.visitMethodInsn(Opcodes.INVOKEINTERFACE, "net/minecraft/world/level/levelgen/DensityFunction$FunctionContext",
              "block" + f.toUpperCase(), "()I", true);
          mv.visitFieldInsn(Opcodes.PUTFIELD, GEN_NAME, f, "I");
        }
        for (int s = 0; s < segs; s++) {
          mv.visitVarInsn(Opcodes.ALOAD, 0);
          mv.visitMethodInsn(Opcodes.INVOKEVIRTUAL, GEN_NAME, "s" + s, "()V", false);
        }
        loadSlot(mv, rootSlot);
        mv.visitInsn(Opcodes.DRETURN);
        mv.visitMaxs(0, 0);
        mv.visitEnd();
      }
      // fillArray(double[], ContextProvider): array[i] = compute(provider.forIndex(i))
      {
        MethodVisitor mv = cw.visitMethod(Opcodes.ACC_PUBLIC, "fillArray",
            "([DLnet/minecraft/world/level/levelgen/DensityFunction$ContextProvider;)V", null, null);
        mv.visitCode();
        mv.visitInsn(Opcodes.ICONST_0); mv.visitVarInsn(Opcodes.ISTORE, 3);
        Label loop = new Label(), done = new Label();
        mv.visitLabel(loop);
        mv.visitVarInsn(Opcodes.ILOAD, 3); mv.visitVarInsn(Opcodes.ALOAD, 1);
        mv.visitInsn(Opcodes.ARRAYLENGTH);
        mv.visitJumpInsn(Opcodes.IF_ICMPGE, done);
        mv.visitVarInsn(Opcodes.ALOAD, 1); mv.visitVarInsn(Opcodes.ILOAD, 3);
        mv.visitVarInsn(Opcodes.ALOAD, 0);
        mv.visitVarInsn(Opcodes.ALOAD, 2); mv.visitVarInsn(Opcodes.ILOAD, 3);
        mv.visitMethodInsn(Opcodes.INVOKEINTERFACE,
            "net/minecraft/world/level/levelgen/DensityFunction$ContextProvider", "forIndex",
            "(I)Lnet/minecraft/world/level/levelgen/DensityFunction$FunctionContext;", true);
        mv.visitMethodInsn(Opcodes.INVOKEVIRTUAL, GEN_NAME, "compute", "(" + CTX + ")D", false);
        mv.visitInsn(Opcodes.DASTORE);
        mv.visitIincInsn(3, 1);
        mv.visitJumpInsn(Opcodes.GOTO, loop);
        mv.visitLabel(done);
        mv.visitInsn(Opcodes.RETURN);
        mv.visitMaxs(0, 0);
        mv.visitEnd();
      }
      // minValue / maxValue / mapAll / codec
      emitDoubleGetter(cw, "minValue", "rootMin");
      emitDoubleGetter(cw, "maxValue", "rootMax");
      {
        MethodVisitor mv = cw.visitMethod(Opcodes.ACC_PUBLIC, "mapAll",
            "(Lnet/minecraft/world/level/levelgen/DensityFunction$Visitor;)" + FN, null, null);
        mv.visitCode(); mv.visitVarInsn(Opcodes.ALOAD, 0); mv.visitInsn(Opcodes.ARETURN);
        mv.visitMaxs(0, 0); mv.visitEnd();
      }
      {
        MethodVisitor mv = cw.visitMethod(Opcodes.ACC_PUBLIC, "codec",
            "()Lnet/minecraft/util/KeyDispatchDataCodec;", null, null);
        mv.visitCode();
        loadRef(mv, 0);
        mv.visitTypeInsn(Opcodes.CHECKCAST, "net/minecraft/world/level/levelgen/DensityFunction");
        mv.visitMethodInsn(Opcodes.INVOKEINTERFACE, "net/minecraft/world/level/levelgen/DensityFunction",
            "codec", "()Lnet/minecraft/util/KeyDispatchDataCodec;", true);
        mv.visitInsn(Opcodes.ARETURN);
        mv.visitMaxs(0, 0); mv.visitEnd();
      }
      cw.visitEnd();
      byte[] bytes = cw.toByteArray();
      try {
        Class<?> gen = MethodHandles.lookup().defineClass(bytes);
        return (DensityFunction) gen.getConstructor(Object[].class, int.class, double.class, double.class)
            .newInstance(refsArr, temps, rootNode.minValue(), rootNode.maxValue());
      } catch (ReflectiveOperationException e) { throw new RuntimeException(e); }
    }

    private static void emitDoubleGetter(ClassWriter cw, String name, String field) {
      MethodVisitor mv = cw.visitMethod(Opcodes.ACC_PUBLIC, name, "()D", null, null);
      mv.visitCode();
      mv.visitVarInsn(Opcodes.ALOAD, 0);
      mv.visitFieldInsn(Opcodes.GETFIELD, GEN_NAME, field, "D");
      mv.visitInsn(Opcodes.DRETURN);
      mv.visitMaxs(0, 0); mv.visitEnd();
    }

    private static void pushInt(MethodVisitor mv, int v) {
      if (v >= -1 && v <= 5) { mv.visitInsn(Opcodes.ICONST_0 + v); }
      else if (v >= -128 && v <= 127) { mv.visitIntInsn(Opcodes.BIPUSH, v); }
      else if (v >= -32768 && v <= 32767) { mv.visitIntInsn(Opcodes.SIPUSH, v); }
      else { mv.visitLdcInsn(v); }
    }

    private static void loadSlot(MethodVisitor mv, int slot) {
      mv.visitVarInsn(Opcodes.ALOAD, 0);
      mv.visitFieldInsn(Opcodes.GETFIELD, GEN_NAME, "t", "[D");
      pushInt(mv, slot);
      mv.visitInsn(Opcodes.DALOAD);
    }

    private static void storeSlot(MethodVisitor mv, int slot) {
      // stack: [value] -> assumes value was just stored to scratch local 1 by caller path:
      mv.visitVarInsn(Opcodes.ALOAD, 0);
      mv.visitFieldInsn(Opcodes.GETFIELD, GEN_NAME, "t", "[D");
      pushInt(mv, slot);
      mv.visitVarInsn(Opcodes.DLOAD, 1);
      mv.visitInsn(Opcodes.DASTORE);
    }

    /** value-computing sequence leaves one double on the stack; caller stores to scratch then slot. */
    private static void storeResult(MethodVisitor mv, int slot) {
      mv.visitVarInsn(Opcodes.DSTORE, 1);
      storeSlot(mv, slot);
    }

    private static void loadRef(MethodVisitor mv, int idx) {
      mv.visitVarInsn(Opcodes.ALOAD, 0);
      mv.visitFieldInsn(Opcodes.GETFIELD, GEN_NAME, "refs", "[Ljava/lang/Object;");
      pushInt(mv, idx);
      mv.visitInsn(Opcodes.AALOAD);
    }

    private static void loadHolder(MethodVisitor mv, int idx) {
      loadRef(mv, idx);
      mv.visitTypeInsn(Opcodes.CHECKCAST, "net/minecraft/world/level/levelgen/DensityFunction$NoiseHolder");
    }

    private static void loadCoord(MethodVisitor mv, String f) {
      mv.visitVarInsn(Opcodes.ALOAD, 0);
      mv.visitFieldInsn(Opcodes.GETFIELD, GEN_NAME, f, "I");
      mv.visitInsn(Opcodes.I2D);
    }

    private static void emitInstr(MethodVisitor mv, Instr in) {
      switch (in.op) {
        case CONST -> { mv.visitLdcInsn(in.d1); storeResult(mv, in.slot); }
        case ADD -> { loadSlot(mv, in.a); loadSlot(mv, in.b); mv.visitInsn(Opcodes.DADD); storeResult(mv, in.slot); }
        case MUL -> { loadSlot(mv, in.a); loadSlot(mv, in.b); mv.visitInsn(Opcodes.DMUL); storeResult(mv, in.slot); }
        case AP2_MUL -> {
          // stock: a == 0.0 ? 0 : a*b. dcmpl(a,0) is 0 iff a is either zero (or -0.0).
          Label lMul = new Label(), lEnd = new Label();
          loadSlot(mv, in.a); mv.visitInsn(Opcodes.DCONST_0); mv.visitInsn(Opcodes.DCMPL);
          mv.visitJumpInsn(Opcodes.IFNE, lMul);
          mv.visitInsn(Opcodes.DCONST_0);
          mv.visitJumpInsn(Opcodes.GOTO, lEnd);
          mv.visitLabel(lMul);
          loadSlot(mv, in.a); loadSlot(mv, in.b); mv.visitInsn(Opcodes.DMUL);
          mv.visitLabel(lEnd); storeResult(mv, in.slot);
        }
        case AP2_MIN -> {
          // stock: dcmpl(a, b.minValue); ifge -> Math.min path, else a (incl. NaN).
          Label lMin = new Label(), lEnd = new Label();
          loadSlot(mv, in.a); mv.visitLdcInsn(in.d1); mv.visitInsn(Opcodes.DCMPL);
          mv.visitJumpInsn(Opcodes.IFGE, lMin);
          loadSlot(mv, in.a); mv.visitJumpInsn(Opcodes.GOTO, lEnd);
          mv.visitLabel(lMin);
          loadSlot(mv, in.a); loadSlot(mv, in.b);
          mv.visitMethodInsn(Opcodes.INVOKESTATIC, "java/lang/Math", "min", "(DD)D", false);
          mv.visitLabel(lEnd); storeResult(mv, in.slot);
        }
        case AP2_MAX -> {
          // stock: dcmpl(a, b.maxValue); ifle -> Math.max path (incl. NaN), else a.
          Label lMax = new Label(), lEnd = new Label();
          loadSlot(mv, in.a); mv.visitLdcInsn(in.d1); mv.visitInsn(Opcodes.DCMPL);
          mv.visitJumpInsn(Opcodes.IFLE, lMax);
          loadSlot(mv, in.a); mv.visitJumpInsn(Opcodes.GOTO, lEnd);
          mv.visitLabel(lMax);
          loadSlot(mv, in.a); loadSlot(mv, in.b);
          mv.visitMethodInsn(Opcodes.INVOKESTATIC, "java/lang/Math", "max", "(DD)D", false);
          mv.visitLabel(lEnd); storeResult(mv, in.slot);
        }
        case NOISE -> {
          loadHolder(mv, in.ref);
          loadCoord(mv, "x"); mv.visitLdcInsn(in.d1); mv.visitInsn(Opcodes.DMUL);
          loadCoord(mv, "y"); mv.visitLdcInsn(in.d2); mv.visitInsn(Opcodes.DMUL);
          loadCoord(mv, "z"); mv.visitLdcInsn(in.d1); mv.visitInsn(Opcodes.DMUL);
          mv.visitMethodInsn(Opcodes.INVOKEVIRTUAL,
              "net/minecraft/world/level/levelgen/DensityFunction$NoiseHolder", "getValue", "(DDD)D", false);
          storeResult(mv, in.slot);
        }
        case SHIFT -> {
          loadHolder(mv, in.ref);
          String fa = in.sub == Sub.SHIFT_B ? "z" : "x";
          String fb = in.sub == Sub.SHIFT_A ? null : (in.sub == Sub.SHIFT_B ? "x" : "y");
          String fc = in.sub == Sub.SHIFT_B ? null : "z";
          if (fa != null) { loadCoord(mv, fa); } else { mv.visitInsn(Opcodes.DCONST_0); }
          mv.visitLdcInsn(0.25d); mv.visitInsn(Opcodes.DMUL);
          if (fb != null) { loadCoord(mv, fb); } else { mv.visitInsn(Opcodes.DCONST_0); }
          mv.visitLdcInsn(0.25d); mv.visitInsn(Opcodes.DMUL);
          if (fc != null) { loadCoord(mv, fc); } else { mv.visitInsn(Opcodes.DCONST_0); }
          mv.visitLdcInsn(0.25d); mv.visitInsn(Opcodes.DMUL);
          mv.visitMethodInsn(Opcodes.INVOKEVIRTUAL,
              "net/minecraft/world/level/levelgen/DensityFunction$NoiseHolder", "getValue", "(DDD)D", false);
          mv.visitLdcInsn(4.0d); mv.visitInsn(Opcodes.DMUL);
          storeResult(mv, in.slot);
        }
        case SHIFTED -> {
          loadHolder(mv, in.ref);
          loadCoord(mv, "x"); mv.visitLdcInsn(in.d1); mv.visitInsn(Opcodes.DMUL); loadSlot(mv, in.a); mv.visitInsn(Opcodes.DADD);
          loadCoord(mv, "y"); mv.visitLdcInsn(in.d2); mv.visitInsn(Opcodes.DMUL); loadSlot(mv, in.b); mv.visitInsn(Opcodes.DADD);
          loadCoord(mv, "z"); mv.visitLdcInsn(in.d1); mv.visitInsn(Opcodes.DMUL); loadSlot(mv, in.c); mv.visitInsn(Opcodes.DADD);
          mv.visitMethodInsn(Opcodes.INVOKEVIRTUAL,
              "net/minecraft/world/level/levelgen/DensityFunction$NoiseHolder", "getValue", "(DDD)D", false);
          storeResult(mv, in.slot);
        }
        case YCLAMP -> {
          loadCoord(mv, "y");
          mv.visitLdcInsn((double) in.ints[0]); mv.visitLdcInsn((double) in.ints[1]);
          mv.visitLdcInsn(in.d1); mv.visitLdcInsn(in.d2);
          mv.visitMethodInsn(Opcodes.INVOKESTATIC, "net/minecraft/util/Mth", "clampedMap", "(DDDDD)D", false);
          storeResult(mv, in.slot);
        }
        case RANGE_SELECT -> {
          // stock: dcmpl(v,min); ifge -> check max (NaN: -1 -> out). dcmpg(v,max); ifge -> out (NaN: 1 -> out).
          Label lMax = new Label(), lOut = new Label(), lEnd = new Label();
          loadSlot(mv, in.a); mv.visitLdcInsn(in.d1); mv.visitInsn(Opcodes.DCMPL);
          mv.visitJumpInsn(Opcodes.IFGE, lMax);
          loadSlot(mv, in.c); mv.visitJumpInsn(Opcodes.GOTO, lEnd);
          mv.visitLabel(lMax);
          loadSlot(mv, in.a); mv.visitLdcInsn(in.d2); mv.visitInsn(Opcodes.DCMPG);
          mv.visitJumpInsn(Opcodes.IFGE, lOut);
          loadSlot(mv, in.b); mv.visitJumpInsn(Opcodes.GOTO, lEnd);
          mv.visitLabel(lOut); loadSlot(mv, in.c);
          mv.visitLabel(lEnd); storeResult(mv, in.slot);
        }
        case CLAMP -> {
          loadSlot(mv, in.a); mv.visitLdcInsn(in.d1); mv.visitLdcInsn(in.d2);
          mv.visitMethodInsn(Opcodes.INVOKESTATIC, "net/minecraft/util/Mth", "clamp", "(DDD)D", false);
          storeResult(mv, in.slot);
        }
        case MULARG -> { loadSlot(mv, in.a); mv.visitLdcInsn(in.d1); mv.visitInsn(Opcodes.DMUL); storeResult(mv, in.slot); }
        case ADDARG -> { loadSlot(mv, in.a); mv.visitLdcInsn(in.d1); mv.visitInsn(Opcodes.DADD); storeResult(mv, in.slot); }
        case MAP_ABS -> { loadSlot(mv, in.a); mv.visitMethodInsn(Opcodes.INVOKESTATIC, "java/lang/Math", "abs", "(D)D", false); storeResult(mv, in.slot); }
        case MAP_SQUARE -> { loadSlot(mv, in.a); loadSlot(mv, in.a); mv.visitInsn(Opcodes.DMUL); storeResult(mv, in.slot); }
        case MAP_CUBE -> { loadSlot(mv, in.a); loadSlot(mv, in.a); mv.visitInsn(Opcodes.DMUL); loadSlot(mv, in.a); mv.visitInsn(Opcodes.DMUL); storeResult(mv, in.slot); }
        case MAP_HALF_NEG, MAP_QUARTER_NEG -> {
          // stock: dcmpl(v,0); ifle -> scaled path (v <= 0, incl. NaN), else v.
          Label lScale = new Label(), lEnd = new Label();
          loadSlot(mv, in.a); mv.visitInsn(Opcodes.DCONST_0); mv.visitInsn(Opcodes.DCMPL);
          mv.visitJumpInsn(Opcodes.IFLE, lScale);
          loadSlot(mv, in.a); mv.visitJumpInsn(Opcodes.GOTO, lEnd);
          mv.visitLabel(lScale); loadSlot(mv, in.a);
          mv.visitLdcInsn(in.op == Op.MAP_HALF_NEG ? 0.5d : 0.25d); mv.visitInsn(Opcodes.DMUL);
          mv.visitLabel(lEnd); storeResult(mv, in.slot);
        }
        case MAP_SQUEEZE -> {
          loadSlot(mv, in.a); mv.visitLdcInsn(-1.0d); mv.visitLdcInsn(1.0d);
          mv.visitMethodInsn(Opcodes.INVOKESTATIC, "net/minecraft/util/Mth", "clamp", "(DDD)D", false);
          mv.visitVarInsn(Opcodes.DSTORE, 3);
          mv.visitVarInsn(Opcodes.DLOAD, 3); mv.visitLdcInsn(2.0d); mv.visitInsn(Opcodes.DDIV);
          mv.visitVarInsn(Opcodes.DLOAD, 3); mv.visitVarInsn(Opcodes.DLOAD, 3); mv.visitInsn(Opcodes.DMUL);
          mv.visitVarInsn(Opcodes.DLOAD, 3); mv.visitInsn(Opcodes.DMUL);
          mv.visitLdcInsn(24.0d); mv.visitInsn(Opcodes.DDIV);
          mv.visitInsn(Opcodes.DSUB);
          storeResult(mv, in.slot);
        }
        case WEIRD -> {
          loadRef(mv, in.ref2);
          mv.visitTypeInsn(Opcodes.CHECKCAST, "it/unimi/dsi/fastutil/doubles/Double2DoubleFunction");
          loadSlot(mv, in.a);
          mv.visitMethodInsn(Opcodes.INVOKEINTERFACE, "it/unimi/dsi/fastutil/doubles/Double2DoubleFunction",
              "get", "(D)D", true);
          mv.visitVarInsn(Opcodes.DSTORE, 3); // scaled
          loadHolder(mv, in.ref);
          loadCoord(mv, "x"); mv.visitVarInsn(Opcodes.DLOAD, 3); mv.visitInsn(Opcodes.DDIV);
          loadCoord(mv, "y"); mv.visitVarInsn(Opcodes.DLOAD, 3); mv.visitInsn(Opcodes.DDIV);
          loadCoord(mv, "z"); mv.visitVarInsn(Opcodes.DLOAD, 3); mv.visitInsn(Opcodes.DDIV);
          mv.visitMethodInsn(Opcodes.INVOKEVIRTUAL,
              "net/minecraft/world/level/levelgen/DensityFunction$NoiseHolder", "getValue", "(DDD)D", false);
          mv.visitMethodInsn(Opcodes.INVOKESTATIC, "java/lang/Math", "abs", "(D)D", false);
          mv.visitVarInsn(Opcodes.DLOAD, 3); // scaled (stock multiplies abs by the scaled value)
          mv.visitInsn(Opcodes.DMUL);
          storeResult(mv, in.slot);
        }
        case BLEND -> {
          mv.visitVarInsn(Opcodes.ALOAD, 0);
          mv.visitFieldInsn(Opcodes.GETFIELD, GEN_NAME, "ctx", CTX);
          mv.visitMethodInsn(Opcodes.INVOKEINTERFACE, "net/minecraft/world/level/levelgen/DensityFunction$FunctionContext",
              "getBlender", "()Lnet/minecraft/world/level/levelgen/blending/Blender;", true);
          mv.visitVarInsn(Opcodes.ALOAD, 0);
          mv.visitFieldInsn(Opcodes.GETFIELD, GEN_NAME, "ctx", CTX);
          loadSlot(mv, in.a);
          mv.visitMethodInsn(Opcodes.INVOKEVIRTUAL, "net/minecraft/world/level/levelgen/blending/Blender",
              "blendDensity", "(" + CTX + "D)D", false);
          storeResult(mv, in.slot);
        }
        case SPLINE -> {
          loadRef(mv, in.ref);
          mv.visitVarInsn(Opcodes.ALOAD, 0);
          mv.visitFieldInsn(Opcodes.GETFIELD, GEN_NAME, "ctx", CTX);
          mv.visitVarInsn(Opcodes.ALOAD, 0);
          mv.visitFieldInsn(Opcodes.GETFIELD, GEN_NAME, "t", "[D");
          mv.visitMethodInsn(Opcodes.INVOKESTATIC, "mchyper/density/CompiledRouter", "evalSplineF",
              "(Ljava/lang/Object;" + CTX + "[D)F", false);
          mv.visitInsn(Opcodes.F2D);
          storeResult(mv, in.slot);
        }
        case CALL -> {
          loadRef(mv, in.ref);
          mv.visitTypeInsn(Opcodes.CHECKCAST, "net/minecraft/world/level/levelgen/DensityFunction");
          mv.visitVarInsn(Opcodes.ALOAD, 0);
          mv.visitFieldInsn(Opcodes.GETFIELD, GEN_NAME, "ctx", CTX);
          mv.visitMethodInsn(Opcodes.INVOKEINTERFACE, "net/minecraft/world/level/levelgen/DensityFunction",
              "compute", "(" + CTX + ")D", true);
          storeResult(mv, in.slot);
        }
      }
    }

  }
}
