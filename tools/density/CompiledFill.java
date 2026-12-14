// Compiled noise fill (Stage 4.2c): the density router compiled into segments that the
// stock NoiseChunk drives, so the real fill (NoiseBasedChunkGenerator.doFill) runs faster
// with bit-identical blocks. Nothing in NoiseChunk, Aquifer or the generator is patched:
// the only change is the router a RandomState hands out.
//
// How it plugs in. NoiseChunk's constructor calls router.mapAll(this::wrap) and wraps every
// Marker it meets (interpolated, flat_cache, cache_2d, cache_once, cache_all_in_cell). Each
// router field is replaced by a Template whose mapAll returns, per NoiseChunk, a small
// bound graph: stock Marker records (so NoiseChunk still builds its own interpolators and
// flat caches and drives them as before) whose wrapped function is one compiled Seg.
//
//   router field  ->  [top Seg]  ->  interpolated(col Seg)   NoiseChunk fills cell corners
//                                ->  flat_cache(flat Seg)    NoiseChunk fills its 5x5 grid
//                                ->  unknown node            its own mapAll + compute
//
// What a Seg is. One generated class per region of the graph between markers, evaluating
// lazily and in stock's exact operation order: a branch stock does not take (range_choice
// sides, mul by zero, min/max short-circuits, spline intervals) is not evaluated, a node
// used twice is computed once per point, and a subgraph proven to depend on x and z only
// is computed once per column (what stock's cache_2d does for the nodes a datapack
// marked). Unknown node types are called through their own compute.
//
// The cell fast path. Stock fills a cell (4x8x4 blocks) by evaluating the graph above the
// interpolators 128 times, each interpolator doing a full trilinear lerp3 (7 lerps) per
// block. The top Seg computes the same lerps incrementally (x, then y, then z: lerp3's own
// order, so every intermediate is the identical double) from the corner columns its col
// Segs just filled, and checks its reading of the corners against the stock interpolator
// at one interior block of every cell; any doubt falls back to stock's per-block calls.
//
// Fail closed. A region is compiled only when every marker in it is observably pure where
// stock evaluates it (cache_once above the interpolators and cache_2d over a y-dependent
// function are not: their stock results depend on call order), otherwise that router field
// is mapped exactly as stock. A NoiseChunk with a non-empty Blender, or any visitor that is
// not NoiseChunk-shaped (a mod walking the router), also gets the stock mapping; such a
// visitor's class is remembered, so only its first walk meets a marker stock does not have.
//
// Markers are recognised by behaviour, never by name: on the first NoiseChunk each marker
// type is wrapped around a probe function and classified by what the wrapper does (eager
// grid fill, xz memo, array memo, pass-through).
package mchyper.density;

import java.lang.invoke.MethodHandles;
import java.lang.reflect.Constructor;
import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.lang.reflect.RecordComponent;
import java.util.ArrayList;
import java.util.IdentityHashMap;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicReference;
import java.util.concurrent.atomic.LongAdder;
import mchyper.density.CompiledRouter.Kind;
import mchyper.density.CompiledRouter.Plan;
import mchyper.density.CompiledRouter.SplineData;
import mchyper.density.CompiledRouter.Sub;
import net.minecraft.util.KeyDispatchDataCodec;
import net.minecraft.world.level.levelgen.DensityFunction;
import org.objectweb.asm.ClassWriter;
import org.objectweb.asm.Label;
import org.objectweb.asm.MethodVisitor;
import org.objectweb.asm.Opcodes;
import org.objectweb.asm.Type;

public final class CompiledFill {
  private CompiledFill() {}

  // ------------------------------------------------------------------ public API

  /** Counters the scorecard prints: proof the compiled path ran, and why it did not where it fell back. */
  public static final class Stats {
    public final LongAdder sessions = new LongAdder(), stockSessions = new LongAdder(), foreignVisitors = new LongAdder();
    public final LongAdder cellsFast = new LongAdder(), cellsSlow = new LongAdder(), columns = new LongAdder();
    public final Map<String, LongAdder> slowWhy = new ConcurrentHashMap<>();
    /** NoiseChunks whose aquifer CompiledAquifer replaced, and those that kept stock's (reasons in aquiferStockWhy). */
    public final LongAdder aquifers = new LongAdder(), aquiferStock = new LongAdder();
    public final Map<String, LongAdder> aquiferStockWhy = new ConcurrentHashMap<>();
    public final Map<String, Integer> markerKinds = new TreeMap<>();
    public final List<String> stockFields = new ArrayList<>();
    public volatile int regions, bytes, nodes, memoNodes, columnNodes, interpLeaves, flatLeaves, stockLeaves, assumedConsts;
    public volatile long compileMs;
    public volatile String disabled = "";

    void slow(String why) {
      cellsSlow.increment();
      slowWhy.computeIfAbsent(why, k -> new LongAdder()).increment();
    }

    @Override public String toString() {
      StringBuilder why = new StringBuilder();
      for (Map.Entry<String, LongAdder> e : new TreeMap<>(slowWhy).entrySet()) why.append(' ').append(e.getKey().replace(' ', '_')).append('=').append(e.getValue().sum());
      StringBuilder aq = new StringBuilder();
      for (Map.Entry<String, LongAdder> e : new TreeMap<>(aquiferStockWhy).entrySet()) aq.append(' ').append(e.getKey().replace(' ', '_')).append('=').append(e.getValue().sum());
      return String.format("disabled=%s compile_ms=%d regions=%d bytes=%d nodes=%d memo=%d column_scope=%d interp_leaves=%d flat_leaves=%d stock_leaves=%d assumed_consts=%d stock_fields=%s markers=%s "
              + "sessions=%d stock_sessions=%d foreign_visitors=%d columns=%d cells_fast=%d cells_slow=%d aquifers=%d aquifer_stock=%d%s%s",
          disabled.isEmpty() ? "no" : '"' + disabled + '"', compileMs, regions, bytes, nodes, memoNodes, columnNodes, interpLeaves, flatLeaves, stockLeaves, assumedConsts,
          stockFields, markerKinds, sessions.sum(), stockSessions.sum(), foreignVisitors.sum(), columns.sum(), cellsFast.sum(), cellsSlow.sum(),
          aquifers.sum(), aquiferStock.sum(), why.length() == 0 ? "" : " slow_why:" + why, aq.length() == 0 ? "" : " aquifer_stock_why:" + aq);
    }
  }

  /** A router record (every component a DensityFunction) rebuilt with compiled Templates. */
  public static Object transformRouter(Object router, Stats[] statsOut) {
    Class<?> cls = router.getClass();
    if (!isRouterShape(cls)) throw new IllegalArgumentException("not a router-shaped record: " + cls.getName());
    RecordComponent[] comps = cls.getRecordComponents();
    DensityFunction[] fields = new DensityFunction[comps.length];
    String[] names = new String[comps.length];
    Class<?>[] types = new Class<?>[comps.length];
    for (int i = 0; i < comps.length; i++) {
      fields[i] = (DensityFunction) CompiledRouter.compVal(router, comps[i]);
      names[i] = comps[i].getName();
      types[i] = comps[i].getType();
    }
    Program prog = new Program(fields, names);
    Object[] args = new Object[comps.length];
    for (int i = 0; i < comps.length; i++) args[i] = new Template(prog, i, fields[i]);
    if (statsOut != null) statsOut[0] = prog.stats;
    try {
      Constructor<?> ctor = cls.getDeclaredConstructor(types);
      ctor.setAccessible(true);
      return ctor.newInstance(args);
    } catch (ReflectiveOperationException e) { throw new RuntimeException(e); }
  }

  /** Replaces the router of a RandomState-shaped holder (its one field of a router-shaped
   *  record type) with the compiled router. Returns the counters of the installed program. */
  public static Stats install(Object randomState) {
    Field target = null;
    for (Field f : randomState.getClass().getDeclaredFields()) {
      if (Modifier.isStatic(f.getModifiers()) || !isRouterShape(f.getType())) continue;
      if (target != null) throw new IllegalStateException("two router-shaped fields in " + randomState.getClass().getName());
      target = f;
    }
    if (target == null) throw new IllegalStateException("no router-shaped field in " + randomState.getClass().getName());
    try {
      target.setAccessible(true);
      Stats[] out = new Stats[1];
      target.set(randomState, transformRouter(target.get(randomState), out));
      return out[0];
    } catch (IllegalAccessException e) { throw new RuntimeException(e); }
  }

  private static boolean isRouterShape(Class<?> cls) {
    if (!cls.isRecord()) return false;
    RecordComponent[] comps = cls.getRecordComponents();
    if (comps.length < 2) return false;
    for (RecordComponent rc : comps) if (rc.getType() != DensityFunction.class) return false;
    return true;
  }

  // ------------------------------------------------------------------ runtime: compiled segment base

  /** Extracted spline (per region): Multipoint nodes with float constants or nested Multipoints. */
  public static final class RSpline {
    int coord;            // index into the owning Seg's coord(int) dispatch
    float[] locs, ders, consts;
    RSpline[] subs;       // subs[i] == null: the value is consts[i]
  }

  /** Base of every generated segment class. One instance per NoiseChunk; not thread-safe
   *  (NoiseChunk itself is single-threaded state). */
  public abstract static class Seg implements DensityFunction {
    protected final Object[] refs;
    private final DensityFunction stock;
    private final double minV, maxV;
    protected DensityFunction.FunctionContext ctx;
    private DensityFunction.ContextProvider prov;
    private int pos = -1;          // cell kernel: index whose context has not been positioned yet
    protected int x, y, z;
    protected int pgen = 1, cgen = 1;
    private boolean fresh = true;
    Stats stats;
    Session session;

    // Column tracking (interpolator inners): the arrays NoiseChunk asked this segment to fill
    // for the two most recent x slices, keyed by z. They are the interpolator's own slices.
    boolean track;
    private int curX, prevX, curN, prevN, yBase, yStep, len;
    private int[] curZ = new int[8], prevZ = new int[8];
    private double[][] curA = new double[8][], prevA = new double[8][];

    // Cell kernel (segments above interpolators).
    DensityFunction[] interps = new DensityFunction[0];
    Seg[] cols = new Seg[0];
    private int w, h, cellX, cellY, cellZ, rowBase;
    private double[] fxs, fys, cn, xs;
    private double[][] tab;
    private boolean[] ready;
    private boolean cellMode, cellOff, patternOk;
    private double fzCur;

    protected Seg(Object[] refs, DensityFunction stock, double minV, double maxV) {
      this.refs = refs; this.stock = stock; this.minV = minV; this.maxV = maxV;
    }

    protected abstract double root();

    /** Spline coordinate k (generated: a switch over the region's coordinate nodes). */
    protected double coord(int k) { throw new IllegalStateException("no spline coordinate " + k); }

    protected final void enter(DensityFunction.FunctionContext c) {
      ctx = c;
      int bx = c.blockX(), bz = c.blockZ();
      if (bx != x || bz != z || fresh) { cgen++; x = bx; z = bz; fresh = false; }
      y = c.blockY();
      pgen++;
    }

    /** The context for nodes that need the object itself (unknown nodes, markers, blending). */
    protected final DensityFunction.FunctionContext c() {
      if (pos >= 0) { ctx = prov.forIndex(pos); pos = -1; }
      return ctx;
    }

    @Override public final double compute(DensityFunction.FunctionContext c) { enter(c); return root(); }

    @Override public final void fillArray(double[] a, DensityFunction.ContextProvider p) {
      if (interps.length > 0 && !cellOff && tryCell(a, p)) return;
      if (track) { trackedFill(a, p); return; }
      for (int i = 0; i < a.length; i++) { enter(p.forIndex(i)); a[i] = root(); }
    }

    /** A bound segment mapped again by its chunk's visitor: NoiseChunk does this after it built
     *  its aquifer (cache_all_in_cell(add(finalDensity, beardifier))), the moment to replace it. */
    @Override public final DensityFunction mapAll(DensityFunction.Visitor v) {
      Session s = session;
      if (s != null && !s.aquiferDone) s.aquiferDone = CompiledAquifer.tryInstall(v, stats) == CompiledAquifer.Install.DONE;
      return v.apply(this);
    }
    @Override public final double minValue() { return minV; }
    @Override public final double maxValue() { return maxV; }
    @Override public final KeyDispatchDataCodec<? extends DensityFunction> codec() { return stock.codec(); }

    // ---- helpers the generated code calls (stock's formulas, operand for operand)

    /** Mth.clamp(double, double, double). */
    public static double clamp(double v, double lo, double hi) { return v < lo ? lo : Math.min(v, hi); }

    /** Mapped SQUEEZE. */
    public static double squeeze(double v) { double c = clamp(v, -1.0, 1.0); return c / 2.0 - c * c * c / 24.0; }

    /** Mth.clampedMap(double x5) = clampedLerp(start, end, inverseLerp(v, lo, hi)). */
    public static double clampedMap(double v, double lo, double hi, double start, double end) {
      double d = (v - lo) / (hi - lo);
      if (d < 0.0) return start;
      if (d > 1.0) return end;
      return start + d * (end - start);
    }

    public static double lerp(double d, double s, double e) { return s + d * (e - s); }

    private static float lerpF(float d, float s, float e) { return s + d * (e - s); }

    protected final double blend(double v) {
      DensityFunction.FunctionContext c = c();
      return c.getBlender().blendDensity(c, v);
    }

    /** CubicSpline.Multipoint.apply, float for float; coordinates and nested values are
     *  evaluated exactly when stock evaluates them. */
    protected final float spline(RSpline s) {
      float f = (float) coord(s.coord);
      float[] locs = s.locs;
      int lo = 0, n = locs.length;
      while (n > 0) {             // Mth.binarySearch(0, length, i -> f < locs[i])
        int half = n / 2, mid = lo + half;
        if (f < locs[mid]) n = half; else { lo = mid + 1; n -= half + 1; }
      }
      int i = lo - 1, last = locs.length - 1;
      if (i < 0) return linearExtend(f, locs, splineValue(s, 0), s.ders, 0);
      if (i == last) return linearExtend(f, locs, splineValue(s, last), s.ders, last);
      float f1 = locs[i], f2 = locs[i + 1];
      float t = (f - f1) / (f2 - f1);
      float d1 = s.ders[i], d2 = s.ders[i + 1];
      float v1 = splineValue(s, i), v2 = splineValue(s, i + 1);
      float a = d1 * (f2 - f1) - (v2 - v1);
      float b = -d2 * (f2 - f1) + (v2 - v1);
      return lerpF(t, v1, v2) + t * (1.0f - t) * lerpF(t, a, b);
    }

    private float splineValue(RSpline s, int i) { RSpline sub = s.subs[i]; return sub == null ? s.consts[i] : spline(sub); }

    private static float linearExtend(float f, float[] locs, float value, float[] ders, int i) {
      float d = ders[i];
      return d == 0.0f ? value : value + d * (f - locs[i]);
    }

    // ---- column tracking

    private void trackedFill(double[] a, DensityFunction.ContextProvider p) {
      int n = a.length, cx = 0, cz = 0, y0 = 0, step = 0;
      boolean ok = n >= 2;
      for (int i = 0; i < n; i++) {
        enter(p.forIndex(i));
        if (i == 0) { cx = x; cz = z; y0 = y; }
        else {
          if (i == 1) step = y - y0;
          if (x != cx || z != cz || y != y0 + i * step) ok = false;
        }
        a[i] = root();
      }
      if (!ok || step <= 0) return;
      if (curN == 0 || cx != curX) {
        int[] tz = prevZ; prevZ = curZ; curZ = tz;
        double[][] ta = prevA; prevA = curA; curA = ta;
        prevX = curX; prevN = curN; curX = cx; curN = 0;
      }
      if (curN > 0 && (y0 != yBase || step != yStep || n != len)) { curN = 0; prevN = 0; }
      if (curN == curZ.length) { curZ = java.util.Arrays.copyOf(curZ, curN * 2); curA = java.util.Arrays.copyOf(curA, curN * 2); }
      curZ[curN] = cz; curA[curN] = a; curN++;
      yBase = y0; yStep = step; len = n;
      stats.columns.increment();
    }

    private double[] column(int bx, int bz) {
      if (curN > 0 && bx == curX) { for (int i = 0; i < curN; i++) if (curZ[i] == bz) return curA[i]; return null; }
      if (prevN > 0 && bx == prevX) { for (int i = 0; i < prevN; i++) if (prevZ[i] == bz) return prevA[i]; }
      return null;
    }

    // ---- cell kernel

    void setCell(DensityFunction[] interps, Seg[] cols) {
      this.interps = interps; this.cols = cols;
      cn = new double[interps.length * 8];
      ready = new boolean[interps.length];
      tab = new double[interps.length][];
    }

    /** Interpolator leaf k: in the cell kernel, lerp3's last step over the cell's tables;
     *  otherwise the stock interpolator's own compute. */
    protected final double interp(int k) {
      if (cellMode) {
        if (!ready[k]) buildTab(k);
        double[] t = tab[k];
        double a = t[rowBase], b = t[rowBase + 1];
        return a + fzCur * (b - a);
      }
      return interps[k].compute(c());
    }

    /** lerp3(dx, dy, dz, n000, n100, n010, n110, n001, n101, n011, n111) evaluates x first
     *  (4 lerps), then y (2), then z (1). The x and y steps do not depend on z, so they are
     *  tabulated per cell: the same operations on the same operands, done once. */
    private void buildTab(int k) {
      int o = k * 8, w = this.w, h = this.h;
      double[] c = cn, t = tab[k], q = xs;
      double n000 = c[o], n100 = c[o + 1], n010 = c[o + 2], n110 = c[o + 3], n001 = c[o + 4], n101 = c[o + 5], n011 = c[o + 6], n111 = c[o + 7];
      for (int xi = 0; xi < w; xi++) {
        double f = fxs[xi];
        int b = xi * 4;
        q[b] = lerp(f, n000, n100); q[b + 1] = lerp(f, n010, n110); q[b + 2] = lerp(f, n001, n101); q[b + 3] = lerp(f, n011, n111);
      }
      int idx = 0;
      for (int yi = h - 1; yi >= 0; yi--) {
        double g = fys[yi];
        for (int xi = 0; xi < w; xi++) {
          int b = xi * 4;
          t[idx++] = lerp(g, q[b], q[b + 1]);
          t[idx++] = lerp(g, q[b + 2], q[b + 3]);
        }
      }
      ready[k] = true;
    }

    private boolean slow(String why) { stats.slow(why); return false; }

    /** Fills one cell when the provider is a NoiseChunk in its cell-filling state: index i is
     *  block (x = i/w mod w, y = h-1 - i/(w*w), z = i mod w) of the cell, the corner columns
     *  are the ones the col segments filled, and the stock interpolators agree with this
     *  segment's reading of the corners at an interior block. */
    private boolean tryCell(double[] out, DensityFunction.ContextProvider p) {
      int n = out.length, K = interps.length;
      DensityFunction.FunctionContext c0 = p.forIndex(0);
      if ((Object) c0 != (Object) p) return slow("provider is not its own context");
      Seg g = cols[0];
      if (g.curN == 0 || g.prevN == 0) return slow("no corner columns yet");
      int w = g.curX - g.prevX, h = g.yStep;
      if (w <= 0 || h <= 0 || n != w * w * h) return slow("array is not one cell");
      int x0 = g.prevX, y0 = c0.blockY() - (h - 1), z0 = c0.blockZ();
      if (c0.blockX() != x0) return slow("cell is not between the two filled slices");
      if (w != this.w || h != this.h) {
        this.w = w; this.h = h; patternOk = false;
        fxs = new double[w]; fys = new double[h]; xs = new double[w * 4];
        for (int i = 0; i < w; i++) fxs[i] = (double) i / (double) w;
        for (int i = 0; i < h; i++) fys[i] = (double) i / (double) h;
        for (int k = 0; k < K; k++) tab[k] = new double[w * h * 2];
      }
      if (!patternOk) {                    // once per NoiseChunk: every index, not a sample
        for (int i = 0; i < n; i++) {
          DensityFunction.FunctionContext c = p.forIndex(i);
          if (c.blockX() != x0 + (i / w) % w || c.blockY() != y0 + h - 1 - i / (w * w) || c.blockZ() != z0 + i % w) {
            cellOff = true;
            return slow("index order is not y-desc, x, z");
          }
        }
        patternOk = true;
      } else {
        DensityFunction.FunctionContext c = p.forIndex(1 % n);
        if (c.blockX() != x0 + (1 / w) % w || c.blockZ() != z0 + 1 % w) return slow("index order changed");
        c = p.forIndex(n - 1);
        if (c.blockX() != x0 + w - 1 || c.blockY() != y0 || c.blockZ() != z0 + w - 1) return slow("index order changed");
      }
      double[] cn = this.cn;
      for (int k = 0; k < K; k++) {
        Seg ck = cols[k];
        if (ck.yStep != h || ck.curX != g.curX || ck.prevX != g.prevX) return slow("columns out of step");
        int rel = y0 - ck.yBase;
        if (rel < 0 || rel % h != 0) return slow("cell is off the corner grid");
        int j = rel / h;
        if (j + 1 >= ck.len) return slow("cell is off the corner grid");
        double[] a00 = ck.column(x0, z0), a01 = ck.column(x0, z0 + w), a10 = ck.column(x0 + w, z0), a11 = ck.column(x0 + w, z0 + w);
        if (a00 == null || a01 == null || a10 == null || a11 == null) return slow("corner column missing");
        int o = k * 8;       // noiseXYZ: slice0/1 is x, [z or z+1], [y or y+1]
        cn[o] = a00[j]; cn[o + 1] = a10[j]; cn[o + 2] = a00[j + 1]; cn[o + 3] = a10[j + 1];
        cn[o + 4] = a01[j]; cn[o + 5] = a11[j]; cn[o + 6] = a01[j + 1]; cn[o + 7] = a11[j + 1];
        ready[k] = false;
      }
      // Check the corner reading against the stock interpolators where every corner has weight.
      int vx = Math.min(1, w - 1), vy = Math.min(1, h - 1), vz = Math.min(1, w - 1);
      DensityFunction.FunctionContext cv = p.forIndex(((h - 1 - vy) * w + vx) * w + vz);
      double fx = fxs[vx], fy = fys[vy], fz = fxs[vz];
      for (int k = 0; k < K; k++) {
        int o = k * 8;
        double got = lerp(fz, lerp(fy, lerp(fx, cn[o], cn[o + 1]), lerp(fx, cn[o + 2], cn[o + 3])),
            lerp(fy, lerp(fx, cn[o + 4], cn[o + 5]), lerp(fx, cn[o + 6], cn[o + 7])));
        double want = interps[k].compute(cv);
        if (Double.doubleToRawLongBits(got) != Double.doubleToRawLongBits(want)) return slow("stock interpolator disagrees");
      }
      cellX = x0; cellY = y0; cellZ = z0;
      prov = p;
      runCell(out);
      prov = null;
      p.forIndex(n - 1);      // leave the provider where stock's last forIndex leaves it
      stats.cellsFast.increment();
      return true;
    }

    private void runCell(double[] out) {
      int w = this.w, h = this.h, i = 0;
      cellMode = true;
      for (int yi = h - 1; yi >= 0; yi--) {
        int by = cellY + yi;
        for (int xi = 0; xi < w; xi++) {
          rowBase = ((h - 1 - yi) * w + xi) * 2;
          int bx = cellX + xi;
          for (int zi = 0; zi < w; zi++) {
            int bz = cellZ + zi;
            if (bx != x || bz != z || fresh) { cgen++; x = bx; z = bz; fresh = false; }
            y = by;
            pgen++;
            pos = i;
            fzCur = fxs[zi];
            out[i++] = root();
          }
        }
      }
      cellMode = false;
      pos = -1;
    }
  }

  // ------------------------------------------------------------------ runtime: template, session

  /** What a router field holds. Evaluated directly it is the stock function; mapped by a
   *  NoiseChunk it is that chunk's bound compiled graph. */
  static final class Template implements DensityFunction {
    final Program prog; final int field; final DensityFunction stock;

    Template(Program prog, int field, DensityFunction stock) { this.prog = prog; this.field = field; this.stock = stock; }

    @Override public double compute(FunctionContext c) { return stock.compute(c); }
    @Override public void fillArray(double[] a, ContextProvider p) { stock.fillArray(a, p); }
    @Override public double minValue() { return stock.minValue(); }
    @Override public double maxValue() { return stock.maxValue(); }
    @Override public KeyDispatchDataCodec<? extends DensityFunction> codec() { return stock.codec(); }

    @Override public DensityFunction mapAll(Visitor v) {
      Session s = prog.session(v);
      return s == null ? stock.mapAll(v) : s.resolve(prog.fieldRef[field], v);
    }
  }

  /** Rides in the NoiseChunk's own wrap memo (all carriers of a program are equal, so one
   *  NoiseChunk keeps the first) and so ties the session's lifetime and identity to the chunk. */
  static final class Carrier implements DensityFunction {
    static final ThreadLocal<Carrier> SEEN = new ThreadLocal<>();
    final Program prog;
    Session session;

    Carrier(Program prog) { this.prog = prog; }

    @Override public boolean equals(Object o) { return o instanceof Carrier c && c.prog == prog; }
    @Override public int hashCode() { return System.identityHashCode(prog); }
    @Override public double compute(FunctionContext c) { SEEN.set(this); return 0.0; }
    @Override public void fillArray(double[] a, ContextProvider p) { java.util.Arrays.fill(a, 0.0); }
    @Override public DensityFunction mapAll(Visitor v) { return this; }
    @Override public double minValue() { return 0.0; }
    @Override public double maxValue() { return 0.0; }
    @Override public KeyDispatchDataCodec<? extends DensityFunction> codec() { throw new UnsupportedOperationException(); }
  }

  /** Calibration probe: a function whose calls and values identify what a wrapper does. */
  static final class Probe implements DensityFunction {
    int calls, fills;
    boolean allYZero = true;

    static double value(FunctionContext c) { return c.blockX() * 3.0 + c.blockY() * 7.0 + c.blockZ() * 11.0 + 0.5; }

    @Override public double compute(FunctionContext c) { calls++; if (c.blockY() != 0) allYZero = false; return value(c); }
    @Override public void fillArray(double[] a, ContextProvider p) { fills++; java.util.Arrays.fill(a, 0.0); }
    @Override public DensityFunction mapAll(Visitor v) { return this; }
    @Override public double minValue() { return -1.0e9; }
    @Override public double maxValue() { return 1.0e9; }
    @Override public KeyDispatchDataCodec<? extends DensityFunction> codec() { throw new UnsupportedOperationException(); }
  }

  static final class RecProvider implements DensityFunction.ContextProvider {
    int direct, indexed;
    @Override public DensityFunction.FunctionContext forIndex(int i) { indexed++; return new DensityFunction.SinglePointContext(i, 0, 0); }
    @Override public void fillAllDirectly(double[] a, DensityFunction f) { direct++; }
  }

  private enum MKind { INTERP, FLAT, C2D, ONCE, CELL, TRANSPARENT, UNKNOWN }

  private enum RKind { TOP, INTERP_INNER, FLAT_INNER }

  /** Something bound once per NoiseChunk. */
  private abstract static class BoundRef { int slot; }

  private static final class RegionRef extends BoundRef { Region region; }

  private static final class MarkerRef extends BoundRef { DensityFunction marker; Object type; BoundRef inner; }

  private static final class StockRef extends BoundRef { DensityFunction node; }

  static final class Session {
    final Program prog;
    final DensityFunction[] bound;
    boolean aquiferDone;

    Session(Program prog) { this.prog = prog; this.bound = new DensityFunction[prog.slots]; }

    DensityFunction resolve(BoundRef ref, DensityFunction.Visitor v) {
      DensityFunction b = bound[ref.slot];
      if (b != null) return b;
      if (ref instanceof StockRef s) b = s.node.mapAll(v);
      else if (ref instanceof MarkerRef m) b = v.apply(prog.newMarker(m.type, resolve(m.inner, v)));
      else {
        Region r = ((RegionRef) ref).region;
        Object[] refs = new Object[r.refs.size()];
        for (int i = 0; i < refs.length; i++) {
          Object o = r.refs.get(i);
          refs[i] = o instanceof BoundRef br ? resolve(br, v) : o;
        }
        Seg seg;
        try { seg = (Seg) r.ctor.newInstance(refs, r.root, r.minV, r.maxV); }
        catch (ReflectiveOperationException e) { throw new RuntimeException(e); }
        seg.stats = prog.stats;
        seg.session = this;
        seg.track = r.kind == RKind.INTERP_INNER;
        if (!r.interps.isEmpty()) {
          DensityFunction[] in = new DensityFunction[r.interps.size()];
          Seg[] cols = new Seg[in.length];
          for (int k = 0; k < in.length; k++) {
            MarkerRef m = r.interps.get(k);
            cols[k] = (Seg) resolve(m.inner, v);
            in[k] = resolve(m, v);
          }
          seg.setCell(in, cols);
        }
        b = seg;
      }
      bound[ref.slot] = b;
      return b;
    }
  }

  // ------------------------------------------------------------------ compile time: program

  private static final class Invalid extends Exception {
    Invalid(String why) { super(why, null, false, false); }
  }

  /** The visitor being calibrated on does not wrap markers as a NoiseChunk does. */
  private static final class NotNoiseChunk extends Exception {
    NotNoiseChunk() { super("visitor is not a NoiseChunk's", null, false, false); }
  }

  private enum Op {
    CONST, ADD, MUL, MIN, MAX, RANGE, CLAMP, MULARG, ADDARG, ABS, SQUARE, CUBE, HALF_NEG, QUARTER_NEG, SQUEEZE,
    NOISE, SHIFT_A, SHIFT_B, SHIFT_ALL, SHIFTED, YCLAMP, WEIRD, BLEND, SPLINE, LEAF, INTERP
  }

  private enum Mode { INLINE, MEMO, OUTLINE }

  private static final class RNode {
    Op op;
    RNode[] kids = new RNode[0];
    double d1, d2, d3, d4;
    int ref = -1, ref2 = -1;     // indices into the region's refs
    int uses, id = -1, weight = 1;
    boolean yFree, forceMemo, boundary;
    Mode mode = Mode.INLINE;
  }

  private static final class Region {
    RKind kind;
    DensityFunction root;
    RNode rootNode;
    final List<Object> refs = new ArrayList<>();          // static objects, or BoundRef leaves
    final List<Class<?>> refTypes = new ArrayList<>();
    final List<MarkerRef> interps = new ArrayList<>();
    final List<RNode> order = new ArrayList<>();
    final List<RNode> coords = new ArrayList<>();
    Constructor<?> ctor;
    double minV, maxV;
  }

  static final class Program {
    final DensityFunction[] stockFields;
    final String[] fieldNames;
    final Stats stats = new Stats();
    private final IdentityHashMap<DensityFunction, Plan> plans = new IdentityHashMap<>();
    private final IdentityHashMap<DensityFunction, Boolean> yFreeMemo = new IdentityHashMap<>();
    private final IdentityHashMap<DensityFunction, Double> assumedConst = new IdentityHashMap<>();
    private final IdentityHashMap<Object, MKind> kindOf = new IdentityHashMap<>();
    private final IdentityHashMap<Object, Class<?>> wrapperOf = new IdentityHashMap<>();
    private final Map<String, BoundRef> regionRefs = new java.util.HashMap<>();
    private final IdentityHashMap<DensityFunction, StockRef> stockRefs = new IdentityHashMap<>();
    private final IdentityHashMap<DensityFunction, MarkerRef> markerRefs = new IdentityHashMap<>();
    private final IdentityHashMap<DensityFunction, Integer> nodeIds = new IdentityHashMap<>();
    private final ClassValue<boolean[]> foreignClass = new ClassValue<>() {
      @Override protected boolean[] computeValue(Class<?> c) { return new boolean[1]; }
    };
    private Constructor<?> markerCtor;
    private Object onceType;
    private volatile boolean ready;
    private volatile boolean disabled;
    BoundRef[] fieldRef;
    int slots;

    Program(DensityFunction[] stockFields, String[] fieldNames) { this.stockFields = stockFields; this.fieldNames = fieldNames; }

    DensityFunction newMarker(Object type, DensityFunction inner) {
      try { return (DensityFunction) markerCtor.newInstance(type, inner); }
      catch (ReflectiveOperationException e) { throw new RuntimeException(e); }
    }

    /** The session of the NoiseChunk behind this visitor; null when the stock mapping must be used. */
    Session session(DensityFunction.Visitor v) {
      // A visitor class once seen not to be a NoiseChunk's is never asked again: its walks
      // get the stock graph with nothing added.
      boolean[] foreign = foreignClass.get(v.getClass());
      if (foreign[0]) { stats.foreignVisitors.increment(); return null; }
      if (!ready) {
        prepare(v);
        if (!ready) { foreign[0] = true; return null; }
      }
      if (disabled) return null;
      Object w = v.apply(newMarker(onceType, new Carrier(this)));
      if (w == null || w.getClass() != wrapperOf.get(onceType)) { foreign[0] = true; stats.foreignVisitors.increment(); return null; }
      Carrier.SEEN.set(null);
      ((DensityFunction) w).compute(KEY_CTX);
      Carrier carrier = Carrier.SEEN.get();
      Carrier.SEEN.set(null);
      if (carrier == null || carrier.prog != this) { foreign[0] = true; stats.foreignVisitors.increment(); return null; }
      if (carrier.session == null) {
        Session s = new Session(this);
        // A leaf folded as a constant (blend alpha/offset with no blending) must still be
        // itself for this chunk; a chunk that blends old terrain replaces it, and is mapped stock.
        boolean stock = false;
        for (DensityFunction n : assumedConst.keySet()) if (n.mapAll(v) != n) { stock = true; break; }
        carrier.session = stock ? STOCK_SESSION : s;
        (stock ? stats.stockSessions : stats.sessions).increment();
      }
      return carrier.session == STOCK_SESSION ? null : carrier.session;
    }

    private static final DensityFunction.SinglePointContext KEY_CTX = new DensityFunction.SinglePointContext(0, 0, 0);
    private static final Session STOCK_SESSION = new Session(new Program(new DensityFunction[0], new String[0]));

    private synchronized void prepare(DensityFunction.Visitor v) {
      if (ready) return;
      long t0 = System.nanoTime();
      AtomicReference<Throwable> err = new AtomicReference<>();
      // The graph walk probes stock compute recursively, so it runs on a thread with a big
      // stack (as CompiledRouter.compile does) while this one, the NoiseChunk's, waits.
      Thread t = new Thread(null, () -> {
        try { build(v); } catch (Throwable e) { err.set(e); }
      }, "mchyper-compiled-fill", 256L * 1024 * 1024);
      t.start();
      try { t.join(); } catch (InterruptedException e) { Thread.currentThread().interrupt(); err.set(e); }
      if (err.get() instanceof NotNoiseChunk) { stats.foreignVisitors.increment(); return; }   // not ready: try the next visitor
      if (err.get() != null) {
        disabled = true;
        stats.disabled = String.valueOf(err.get());
        if (Boolean.getBoolean("mchyper.fill.debug")) err.get().printStackTrace();
      }
      stats.compileMs = (System.nanoTime() - t0) / 1_000_000;
      ready = true;
    }

    private Plan plan(DensityFunction n) {
      Plan p = plans.get(n);
      if (p == null) { p = CompiledRouter.classify(n); plans.put(n, p); }
      return p;
    }

    private void build(DensityFunction.Visitor v) throws Exception {
      // 1. a marker record to copy (any marker in the graph), then what each marker type does
      DensityFunction proto = null;
      IdentityHashMap<DensityFunction, Boolean> seen = new IdentityHashMap<>();
      for (DensityFunction f : stockFields) { proto = findMarker(f, seen); if (proto != null) break; }
      if (proto == null) throw new IllegalStateException("router has no markers");
      RecordComponent[] mc = proto.getClass().getRecordComponents();
      markerCtor = proto.getClass().getDeclaredConstructor(mc[0].getType(), mc[1].getType());
      markerCtor.setAccessible(true);
      // A visitor that wraps no marker the way a NoiseChunk does (RandomState's own wiring
      // pass, a mod walking the router) is not the one to calibrate on: it gets the stock
      // mapping and the next visitor is tried. It is asked about one marker at most.
      kindOf.clear(); wrapperOf.clear(); onceType = null;
      Map<String, Integer> kinds = new TreeMap<>();
      boolean recognised = false;
      for (Object type : mc[0].getType().getEnumConstants()) {
        Probe probe = new Probe();
        DensityFunction marker = newMarker(type, probe);
        Object w = v.apply(marker);
        MKind k = behaviour(marker, w, probe);
        if (k == MKind.TRANSPARENT) throw new NotNoiseChunk();
        kindOf.put(type, k);
        wrapperOf.put(type, w == null ? null : w.getClass());
        kinds.merge(k.name(), 1, Integer::sum);
        recognised |= k != MKind.UNKNOWN;
        if (k == MKind.ONCE && onceType == null) onceType = type;
      }
      if (!recognised) throw new NotNoiseChunk();
      stats.markerKinds.putAll(kinds);
      if (onceType == null) throw new IllegalStateException("no pass-through marker to key sessions with");

      // 2. regions, one bound reference per router field
      fieldRef = new BoundRef[stockFields.length];
      for (int i = 0; i < stockFields.length; i++) {
        BoundRef r = regionRef(stockFields[i], RKind.TOP);
        if (r == null) { r = stockRef(stockFields[i]); stats.stockFields.add(fieldNames[i]); }
        fieldRef[i] = r;
      }
      stats.assumedConsts = assumedConst.size();
    }

    private DensityFunction findMarker(DensityFunction n, IdentityHashMap<DensityFunction, Boolean> seen) {
      if (seen.put(n, Boolean.TRUE) != null) return null;
      Plan p = plan(n);
      if (p.markerType != null) return n;
      for (DensityFunction c : p.children) { DensityFunction m = findMarker(c, seen); if (m != null) return m; }
      return null;
    }

    /** What a NoiseChunk made of a marker, from what the wrapper does (see the file header). */
    private static MKind behaviour(DensityFunction marker, Object w, Probe probe) {
      if (!(w instanceof DensityFunction wf)) return MKind.UNKNOWN;
      if (w == marker || w.getClass() == marker.getClass()) return MKind.TRANSPARENT;
      if (probe.calls > 0) return probe.allYZero && probe.fills == 0 ? MKind.FLAT : MKind.UNKNOWN;   // eager grid at y = 0
      DensityFunction.SinglePointContext a = new DensityFunction.SinglePointContext(3, 5, 7),
          b = new DensityFunction.SinglePointContext(3, 9, 7), c = new DensityFunction.SinglePointContext(4, 9, 7);
      double va = wf.compute(a), vb = wf.compute(b), vc = wf.compute(c);
      boolean aOk = CompiledRouter.bitsEq(va, Probe.value(a)), cOk = CompiledRouter.bitsEq(vc, Probe.value(c));
      if (aOk && cOk && CompiledRouter.bitsEq(vb, Probe.value(a)) && probe.calls == 2) return MKind.C2D;   // memo keyed by x and z
      if (!(aOk && cOk && CompiledRouter.bitsEq(vb, Probe.value(b)) && probe.calls == 3)) return MKind.UNKNOWN;
      RecProvider rp = new RecProvider();
      double[] arr = new double[3];
      wf.fillArray(arr, rp);
      wf.fillArray(arr, rp);
      if (rp.direct == 2 && rp.indexed == 0 && probe.fills == 0) return MKind.CELL;     // asks the provider to fill through it
      if (rp.direct == 0 && rp.indexed == 0 && probe.fills == 2) return MKind.INTERP;   // hands the array to the wrapped function
      if (rp.direct == 0 && rp.indexed == 0 && probe.fills == 1) return MKind.ONCE;     // second fill is a copy of the first
      return MKind.UNKNOWN;
    }

    private StockRef stockRef(DensityFunction n) {
      StockRef s = stockRefs.get(n);
      if (s == null) { s = new StockRef(); s.node = n; s.slot = slots++; stockRefs.put(n, s); }
      return s;
    }

    /** x/z-only by structure, markers read as transparent. */
    private boolean yFree(DensityFunction n) {
      Boolean b = yFreeMemo.get(n);
      if (b != null) return b;
      Plan p = plan(n);
      boolean r;
      switch (p.kind) {
        case CONST -> r = true;
        case ALIAS -> r = yFree(p.children[0]);
        case SHIFT -> r = p.sub == Sub.SHIFT_A || p.sub == Sub.SHIFT_B;
        // y * yScale + shiftY with yScale = +-0 and a constant shiftY other than -0.0 is the
        // same double for every y ((+-0) + c == c, and (+-0) + (+0) == +0).
        case SHIFTED -> r = p.dbl[1] == 0.0 && constNotNegZero(p.children[1]) && yFree(p.children[0]) && yFree(p.children[2]);
        case AP2, RANGE_CHOICE, CLAMP, MULARG, ADDARG, MAPPED -> { r = true; for (DensityFunction c : p.children) r &= yFree(c); }
        case SPLINE -> { r = splineExtracted(p.splineData); for (DensityFunction c : p.splineCoords) r = r && yFree(c); }
        case CALLTHROUGH -> r = assumedConstant(n) != null;
        default -> r = false;
      }
      yFreeMemo.put(n, r);
      return r;
    }

    private boolean constNotNegZero(DensityFunction n) {
      Plan p = plan(n);
      while (p.kind == Kind.ALIAS) p = plan(p.children[0]);
      return p.kind == Kind.CONST && Double.doubleToRawLongBits(p.dbl[0]) != Double.doubleToRawLongBits(-0.0);
    }

    /** A node of no known shape whose own bounds say it is a constant (min == max) and whose
     *  compute agrees. Checked again per NoiseChunk: the chunk must map it to itself. */
    private Double assumedConstant(DensityFunction n) {
      Double known = assumedConst.get(n);
      if (known != null) return known;
      double lo = n.minValue(), hi = n.maxValue();
      if (!Double.isFinite(lo) || !CompiledRouter.bitsEq(lo, hi)) return null;
      for (DensityFunction.SinglePointContext pc : CompiledRouter.ALL_PROBES) if (!CompiledRouter.bitsEq(n.compute(pc), lo)) return null;
      assumedConst.put(n, lo);
      return lo;
    }

    private static boolean splineExtracted(SplineData sd) {
      if (sd == null || sd.callthrough != null) return false;
      if (sd.constant != null && sd.locations == null) return true;
      if (sd.locations == null || sd.coordFn == null) return false;
      for (Object v : sd.values) {
        if (v instanceof Float) continue;
        if (!(v instanceof SplineData sub) || !splineExtracted(sub)) return false;
      }
      return true;
    }

    private int nodeId(DensityFunction n) {
      Integer id = nodeIds.get(n);
      if (id == null) { id = nodeIds.size(); nodeIds.put(n, id); }
      return id;
    }

    /** The bound reference of the region rooted at n, or null when it cannot be compiled. */
    private BoundRef regionRef(DensityFunction n, RKind kind) {
      String key = kind + ":" + nodeId(n);
      if (regionRefs.containsKey(key)) return regionRefs.get(key);
      BoundRef out;
      try {
        RegionBuilder rb = new RegionBuilder(kind, n);
        RNode root = rb.node(n);
        root.uses++;
        if (root.op == Op.LEAF && root.kids.length == 0) out = (BoundRef) rb.r.refs.get(root.ref);      // the region is just one bound leaf
        else if (root.op == Op.INTERP) out = rb.r.interps.get(root.ref);
        else {
          rb.finish(root);
          RegionRef rr = new RegionRef();
          rr.region = rb.r; rr.slot = slots++;
          out = rr;
        }
      } catch (Invalid e) {
        stats.slowWhy.computeIfAbsent("region not compiled: " + e.getMessage(), k -> new LongAdder()).increment();
        out = null;
      }
      regionRefs.put(key, out);
      return out;
    }

    // ---------------------------------------------------------------- region builder

    private final class RegionBuilder {
      final Region r = new Region();
      final IdentityHashMap<DensityFunction, RNode> nodes = new IdentityHashMap<>();
      final IdentityHashMap<Object, Integer> refIdx = new IdentityHashMap<>();

      RegionBuilder(RKind kind, DensityFunction root) { r.kind = kind; r.root = root; r.minV = root.minValue(); r.maxV = root.maxValue(); }

      int ref(Object o, Class<?> type) {
        Integer i = refIdx.get(o);
        if (i == null) { i = r.refs.size(); r.refs.add(o); r.refTypes.add(type); refIdx.put(o, i); }
        return i;
      }

      RNode kid(RNode parent, DensityFunction child) throws Invalid {
        RNode k = node(child);
        k.uses++;
        return k;
      }

      RNode node(DensityFunction n0) throws Invalid {
        RNode e = nodes.get(n0);
        if (e != null) return e;
        DensityFunction n = n0;
        Plan p = plan(n);
        while (p.kind == Kind.ALIAS) {       // holders, identity wrappers, and the markers that are transparent here
          if (p.markerType != null) {
            MKind k = kindOf.get(p.markerType);
            if (k == MKind.FLAT || (k == MKind.INTERP && r.kind == RKind.TOP)) break;
            switch (k) {
              case INTERP -> { if (r.kind == RKind.INTERP_INNER) throw new Invalid("interpolated inside interpolated"); }
              case C2D -> { if (!yFree(p.children[0])) throw new Invalid("cache_2d over a function not proven x/z-only"); }
              case ONCE -> { if (r.kind == RKind.TOP) throw new Invalid("cache_once above the interpolators"); }
              case CELL -> { if (r.kind != RKind.FLAT_INNER) throw new Invalid("cache_all_in_cell inside the router"); }
              default -> throw new Invalid("marker of unknown behaviour");
            }
          }
          n = p.children[0];
          e = nodes.get(n);
          if (e != null) { nodes.put(n0, e); return e; }
          p = plan(n);
        }
        RNode x = new RNode();
        switch (p.kind) {
          case ALIAS -> {                    // a marker NoiseChunk wraps: bound per chunk, its inside is a region of its own
            MKind k = kindOf.get(p.markerType);
            RKind innerKind = k == MKind.FLAT ? RKind.FLAT_INNER : RKind.INTERP_INNER;
            BoundRef inner = regionRef(p.children[0], innerKind);
            if (inner == null) leaf(x, stockRef(n), false);
            else {
              MarkerRef m = markerRefs.get(n);
              if (m == null) { m = new MarkerRef(); m.marker = n; m.type = p.markerType; m.inner = inner; m.slot = slots++; markerRefs.put(n, m); }
              if (k == MKind.INTERP && inner instanceof RegionRef) {
                x.op = Op.INTERP;
                int idx = r.interps.indexOf(m);
                if (idx < 0) { idx = r.interps.size(); r.interps.add(m); }
                x.ref = idx;
                stats.interpLeaves++;
              } else {
                leaf(x, m, k == MKind.FLAT && yFree(p.children[0]));
                if (k == MKind.FLAT) stats.flatLeaves++;
              }
            }
          }
          case CONST -> { x.op = Op.CONST; x.d1 = p.dbl[0]; x.yFree = true; }
          case CALLTHROUGH -> {
            Double c = assumedConstant(n);
            if (c != null) { x.op = Op.CONST; x.d1 = c; x.yFree = true; }
            else { leaf(x, stockRef(n), false); stats.stockLeaves++; }
          }
          case NOISE -> { x.op = Op.NOISE; x.ref = ref(p.holder, CompiledRouter.noiseHolderClass); x.d1 = p.dbl[0]; x.d2 = p.dbl[1]; }
          case SHIFT -> {
            x.op = p.sub == Sub.SHIFT_A ? Op.SHIFT_A : p.sub == Sub.SHIFT_B ? Op.SHIFT_B : Op.SHIFT_ALL;
            x.ref = ref(p.holder, CompiledRouter.noiseHolderClass);
            x.yFree = x.op != Op.SHIFT_ALL;
          }
          case SHIFTED -> {
            x.op = Op.SHIFTED; x.ref = ref(p.holder, CompiledRouter.noiseHolderClass); x.d1 = p.dbl[0]; x.d2 = p.dbl[1];
            x.kids = new RNode[]{kid(x, p.children[0]), kid(x, p.children[1]), kid(x, p.children[2])};
            x.yFree = yFree(n);
          }
          case YCLAMP -> { x.op = Op.YCLAMP; x.d1 = p.ints[0]; x.d2 = p.ints[1]; x.d3 = p.dbl[0]; x.d4 = p.dbl[1]; }
          case AP2 -> {
            x.kids = new RNode[]{kid(x, p.children[0]), kid(x, p.children[1])};
            switch (p.sub) {
              case ADD -> x.op = Op.ADD;
              case MUL -> x.op = Op.MUL;
              case MIN -> { x.op = Op.MIN; x.d1 = p.children[1].minValue(); }
              default -> { x.op = Op.MAX; x.d1 = p.children[1].maxValue(); }
            }
            x.yFree = x.kids[0].yFree && x.kids[1].yFree;
          }
          case RANGE_CHOICE -> {
            x.op = Op.RANGE; x.d1 = p.dbl[0]; x.d2 = p.dbl[1];
            x.kids = new RNode[]{kid(x, p.children[0]), kid(x, p.children[1]), kid(x, p.children[2])};
            x.yFree = x.kids[0].yFree && x.kids[1].yFree && x.kids[2].yFree;
          }
          case CLAMP -> { x.op = Op.CLAMP; x.d1 = p.dbl[0]; x.d2 = p.dbl[1]; unary(x, p); }
          case MULARG -> { x.op = Op.MULARG; x.d1 = p.dbl[0]; unary(x, p); }
          case ADDARG -> { x.op = Op.ADDARG; x.d1 = p.dbl[0]; unary(x, p); }
          case MAPPED -> {
            x.op = switch (p.sub) {
              case ABS -> Op.ABS; case SQUARE -> Op.SQUARE; case CUBE -> Op.CUBE; case HALF_NEG -> Op.HALF_NEG;
              case QUARTER_NEG -> Op.QUARTER_NEG; default -> Op.SQUEEZE;
            };
            unary(x, p);
          }
          case WEIRD -> {
            x.op = Op.WEIRD; x.ref = ref(p.holder, CompiledRouter.noiseHolderClass);
            x.ref2 = ref(p.mapperFn, it.unimi.dsi.fastutil.doubles.Double2DoubleFunction.class);
            x.kids = new RNode[]{kid(x, p.children[0])};
          }
          case BLEND -> { x.op = Op.BLEND; x.kids = new RNode[]{kid(x, p.children[0])}; }
          case SPLINE -> {
            SplineData sd = p.splineData;
            if (sd.constant != null && sd.locations == null) { x.op = Op.CONST; x.d1 = (double) sd.constant.floatValue(); x.yFree = true; }
            else if (!splineExtracted(sd)) { leaf(x, stockRef(n), false); stats.stockLeaves++; }
            else {
              x.op = Op.SPLINE;
              List<RNode> kids = new ArrayList<>();
              x.ref = ref(rspline(sd, x, kids), RSpline.class);
              x.kids = kids.toArray(new RNode[0]);
              x.yFree = true;
              for (RNode k : x.kids) x.yFree &= k.yFree;
            }
          }
          default -> throw new Invalid("node kind " + p.kind);
        }
        nodes.put(n0, x);
        nodes.put(n, x);
        r.order.add(x);
        return x;
      }

      private void unary(RNode x, Plan p) throws Invalid {
        x.kids = new RNode[]{kid(x, p.children[0])};
        x.yFree = x.kids[0].yFree;
      }

      private void leaf(RNode x, BoundRef ref, boolean yFree) {
        x.op = Op.LEAF; x.ref = ref(ref, DensityFunction.class); x.yFree = yFree;
      }

      private RSpline rspline(SplineData sd, RNode owner, List<RNode> kids) throws Invalid {
        RSpline s = new RSpline();
        RNode coord = node(sd.coordFn);
        coord.forceMemo = true;                // reached through coord(int), possibly several times per point
        if (!kids.contains(coord)) { kids.add(coord); coord.uses++; }
        int ci = r.coords.indexOf(coord);
        if (ci < 0) { ci = r.coords.size(); r.coords.add(coord); }
        s.coord = ci;
        s.locs = sd.locations; s.ders = sd.derivatives;
        s.consts = new float[sd.values.length];
        s.subs = new RSpline[sd.values.length];
        for (int i = 0; i < sd.values.length; i++) {
          if (sd.values[i] instanceof Float f) s.consts[i] = f;
          else s.subs[i] = rspline((SplineData) sd.values[i], owner, kids);
        }
        return s;
      }

      /** Decide which nodes are memoized (shared, or x/z-only under a y-dependent parent) or
       *  split into their own method, then generate and define the class. */
      void finish(RNode root) {
        r.rootNode = root;
        for (RNode n : r.order) for (RNode k : n.kids) if (k.yFree && !n.yFree) k.boundary = true;
        int ids = 0;
        for (RNode n : r.order) {
          int weight = 1;
          for (RNode k : n.kids) weight += k.mode == Mode.INLINE ? k.weight : 1;
          boolean memo = n.op != Op.CONST && (n.uses > 1 || n.forceMemo || n.boundary || (n == root && n.yFree));
          if (memo) { n.mode = Mode.MEMO; n.id = ids++; stats.memoNodes++; if (n.yFree) stats.columnNodes++; }
          else if (weight > OUTLINE_WEIGHT && n != root) { n.mode = Mode.OUTLINE; n.id = ids++; }
          else n.weight = weight;
          stats.nodes++;
        }
        byte[] bytes = new Emitter(r).emit();
        stats.bytes += bytes.length;
        stats.regions++;
        try {
          Class<?> gen = MethodHandles.lookup().defineClass(bytes);
          r.ctor = gen.getConstructor(Object[].class, DensityFunction.class, double.class, double.class);
        } catch (ReflectiveOperationException e) { throw new RuntimeException(e); }
      }
    }
  }

  private static final int OUTLINE_WEIGHT = 14;
  private static final AtomicInteger SEQ = new AtomicInteger();

  // ------------------------------------------------------------------ compile time: bytecode

  private static final class Emitter {
    private static final String SEG = Type.getInternalName(Seg.class);
    private static final String DF = Type.getInternalName(DensityFunction.class);
    private static final String CTX = Type.getDescriptor(DensityFunction.FunctionContext.class);
    private static final String RSPLINE = Type.getInternalName(RSpline.class);
    private final Region r;
    private final String name = "mchyper/density/FillSeg" + SEQ.incrementAndGet();
    private MethodVisitor mv;
    private int nextLocal;

    Emitter(Region r) { this.r = r; }

    byte[] emit() {
      ClassWriter cw = new ClassWriter(ClassWriter.COMPUTE_FRAMES | ClassWriter.COMPUTE_MAXS) {
        @Override protected String getCommonSuperClass(String a, String b) { return "java/lang/Object"; }
      };
      cw.visit(Opcodes.V17, Opcodes.ACC_PUBLIC | Opcodes.ACC_FINAL, name, null, SEG, null);
      for (int i = 0; i < r.refs.size(); i++)
        cw.visitField(Opcodes.ACC_PRIVATE | Opcodes.ACC_FINAL, "r" + i, Type.getDescriptor(r.refTypes.get(i)), null, null);
      for (RNode n : r.order) {
        if (n.mode != Mode.MEMO) continue;
        cw.visitField(Opcodes.ACC_PRIVATE, "m" + n.id, "D", null, null);
        cw.visitField(Opcodes.ACC_PRIVATE, "s" + n.id, "I", null, null);
      }
      // constructor: super(refs, stock, min, max), then the refs into typed fields
      mv = cw.visitMethod(Opcodes.ACC_PUBLIC, "<init>", "([Ljava/lang/Object;L" + DF + ";DD)V", null, null);
      mv.visitCode();
      mv.visitVarInsn(Opcodes.ALOAD, 0); mv.visitVarInsn(Opcodes.ALOAD, 1); mv.visitVarInsn(Opcodes.ALOAD, 2);
      mv.visitVarInsn(Opcodes.DLOAD, 3); mv.visitVarInsn(Opcodes.DLOAD, 5);
      mv.visitMethodInsn(Opcodes.INVOKESPECIAL, SEG, "<init>", "([Ljava/lang/Object;L" + DF + ";DD)V", false);
      for (int i = 0; i < r.refs.size(); i++) {
        mv.visitVarInsn(Opcodes.ALOAD, 0);
        mv.visitVarInsn(Opcodes.ALOAD, 1); pushInt(i); mv.visitInsn(Opcodes.AALOAD);
        mv.visitTypeInsn(Opcodes.CHECKCAST, Type.getInternalName(r.refTypes.get(i)));
        mv.visitFieldInsn(Opcodes.PUTFIELD, name, "r" + i, Type.getDescriptor(r.refTypes.get(i)));
      }
      mv.visitInsn(Opcodes.RETURN);
      mv.visitMaxs(0, 0); mv.visitEnd();

      // root()
      mv = cw.visitMethod(Opcodes.ACC_PROTECTED, "root", "()D", null, null);
      mv.visitCode(); nextLocal = 1;
      expr(r.rootNode);
      mv.visitInsn(Opcodes.DRETURN);
      mv.visitMaxs(0, 0); mv.visitEnd();

      for (RNode n : r.order) {
        if (n.mode == Mode.MEMO) {
          String gen = n.yFree ? "cgen" : "pgen";
          mv = cw.visitMethod(Opcodes.ACC_PRIVATE, "n" + n.id, "()D", null, null);
          mv.visitCode(); nextLocal = 3;
          Label miss = new Label();
          mv.visitVarInsn(Opcodes.ALOAD, 0); mv.visitFieldInsn(Opcodes.GETFIELD, name, "s" + n.id, "I");
          mv.visitVarInsn(Opcodes.ALOAD, 0); mv.visitFieldInsn(Opcodes.GETFIELD, SEG, gen, "I");
          mv.visitJumpInsn(Opcodes.IF_ICMPNE, miss);
          mv.visitVarInsn(Opcodes.ALOAD, 0); mv.visitFieldInsn(Opcodes.GETFIELD, name, "m" + n.id, "D");
          mv.visitInsn(Opcodes.DRETURN);
          mv.visitLabel(miss);
          body(n);
          mv.visitVarInsn(Opcodes.DSTORE, 1);
          mv.visitVarInsn(Opcodes.ALOAD, 0); mv.visitVarInsn(Opcodes.DLOAD, 1); mv.visitFieldInsn(Opcodes.PUTFIELD, name, "m" + n.id, "D");
          mv.visitVarInsn(Opcodes.ALOAD, 0);
          mv.visitVarInsn(Opcodes.ALOAD, 0); mv.visitFieldInsn(Opcodes.GETFIELD, SEG, gen, "I");
          mv.visitFieldInsn(Opcodes.PUTFIELD, name, "s" + n.id, "I");
          mv.visitVarInsn(Opcodes.DLOAD, 1);
          mv.visitInsn(Opcodes.DRETURN);
          mv.visitMaxs(0, 0); mv.visitEnd();
        } else if (n.mode == Mode.OUTLINE) {
          mv = cw.visitMethod(Opcodes.ACC_PRIVATE, "n" + n.id, "()D", null, null);
          mv.visitCode(); nextLocal = 1;
          body(n);
          mv.visitInsn(Opcodes.DRETURN);
          mv.visitMaxs(0, 0); mv.visitEnd();
        }
      }

      if (!r.coords.isEmpty()) {
        mv = cw.visitMethod(Opcodes.ACC_PROTECTED, "coord", "(I)D", null, null);
        mv.visitCode(); nextLocal = 2;
        Label[] labels = new Label[r.coords.size()];
        for (int i = 0; i < labels.length; i++) labels[i] = new Label();
        Label dflt = new Label();
        mv.visitVarInsn(Opcodes.ILOAD, 1);
        mv.visitTableSwitchInsn(0, labels.length - 1, dflt, labels);
        for (int i = 0; i < labels.length; i++) {
          mv.visitLabel(labels[i]);
          expr(r.coords.get(i));
          mv.visitInsn(Opcodes.DRETURN);
        }
        mv.visitLabel(dflt);
        mv.visitVarInsn(Opcodes.ALOAD, 0); mv.visitVarInsn(Opcodes.ILOAD, 1);
        mv.visitMethodInsn(Opcodes.INVOKESPECIAL, SEG, "coord", "(I)D", false);
        mv.visitInsn(Opcodes.DRETURN);
        mv.visitMaxs(0, 0); mv.visitEnd();
      }
      cw.visitEnd();
      return cw.toByteArray();
    }

    private int local() { int l = nextLocal; nextLocal += 2; return l; }

    private void pushInt(int v) {
      if (v >= -1 && v <= 5) mv.visitInsn(Opcodes.ICONST_0 + v);
      else if (v >= -128 && v <= 127) mv.visitIntInsn(Opcodes.BIPUSH, v);
      else if (v >= -32768 && v <= 32767) mv.visitIntInsn(Opcodes.SIPUSH, v);
      else mv.visitLdcInsn(v);
    }

    private void ldc(double d) { mv.visitLdcInsn(Double.valueOf(d)); }

    private void loadRef(int i) {
      mv.visitVarInsn(Opcodes.ALOAD, 0);
      mv.visitFieldInsn(Opcodes.GETFIELD, name, "r" + i, Type.getDescriptor(r.refTypes.get(i)));
    }

    private void coordD(String f) {
      mv.visitVarInsn(Opcodes.ALOAD, 0);
      mv.visitFieldInsn(Opcodes.GETFIELD, SEG, f, "I");
      mv.visitInsn(Opcodes.I2D);
    }

    private void getValue() {
      mv.visitMethodInsn(Opcodes.INVOKEVIRTUAL, Type.getInternalName(CompiledRouter.noiseHolderClass), "getValue", "(DDD)D", false);
    }

    /** Leaves the node's value on the stack: inline, or a call to its method. */
    private void expr(RNode n) {
      if (n.mode == Mode.INLINE) { body(n); return; }
      mv.visitVarInsn(Opcodes.ALOAD, 0);
      mv.visitMethodInsn(Opcodes.INVOKEVIRTUAL, name, "n" + n.id, "()D", false);
    }

    /** The node's own operation, stock's operands in stock's order; children through expr. */
    private void body(RNode n) {
      switch (n.op) {
        case CONST -> ldc(n.d1);
        case ADD -> { expr(n.kids[0]); expr(n.kids[1]); mv.visitInsn(Opcodes.DADD); }
        case MUL -> {                        // a == 0.0 ? 0.0 : a * b
          int a = local(); Label mul = new Label(), end = new Label();
          expr(n.kids[0]); mv.visitVarInsn(Opcodes.DSTORE, a);
          mv.visitVarInsn(Opcodes.DLOAD, a); mv.visitInsn(Opcodes.DCONST_0); mv.visitInsn(Opcodes.DCMPL);
          mv.visitJumpInsn(Opcodes.IFNE, mul);
          mv.visitInsn(Opcodes.DCONST_0); mv.visitJumpInsn(Opcodes.GOTO, end);
          mv.visitLabel(mul);
          mv.visitVarInsn(Opcodes.DLOAD, a); expr(n.kids[1]); mv.visitInsn(Opcodes.DMUL);
          mv.visitLabel(end);
        }
        case MIN -> {                        // a < b.minValue() ? a : Math.min(a, b)
          int a = local(); Label min = new Label(), end = new Label();
          expr(n.kids[0]); mv.visitVarInsn(Opcodes.DSTORE, a);
          mv.visitVarInsn(Opcodes.DLOAD, a); ldc(n.d1); mv.visitInsn(Opcodes.DCMPG);
          mv.visitJumpInsn(Opcodes.IFGE, min);
          mv.visitVarInsn(Opcodes.DLOAD, a); mv.visitJumpInsn(Opcodes.GOTO, end);
          mv.visitLabel(min);
          mv.visitVarInsn(Opcodes.DLOAD, a); expr(n.kids[1]);
          mv.visitMethodInsn(Opcodes.INVOKESTATIC, "java/lang/Math", "min", "(DD)D", false);
          mv.visitLabel(end);
        }
        case MAX -> {                        // a > b.maxValue() ? a : Math.max(a, b)
          int a = local(); Label max = new Label(), end = new Label();
          expr(n.kids[0]); mv.visitVarInsn(Opcodes.DSTORE, a);
          mv.visitVarInsn(Opcodes.DLOAD, a); ldc(n.d1); mv.visitInsn(Opcodes.DCMPL);
          mv.visitJumpInsn(Opcodes.IFLE, max);
          mv.visitVarInsn(Opcodes.DLOAD, a); mv.visitJumpInsn(Opcodes.GOTO, end);
          mv.visitLabel(max);
          mv.visitVarInsn(Opcodes.DLOAD, a); expr(n.kids[1]);
          mv.visitMethodInsn(Opcodes.INVOKESTATIC, "java/lang/Math", "max", "(DD)D", false);
          mv.visitLabel(end);
        }
        case RANGE -> {                      // v >= lo && v < hi ? whenIn : whenOut
          int v = local(); Label out = new Label(), end = new Label();
          expr(n.kids[0]); mv.visitVarInsn(Opcodes.DSTORE, v);
          mv.visitVarInsn(Opcodes.DLOAD, v); ldc(n.d1); mv.visitInsn(Opcodes.DCMPL);
          mv.visitJumpInsn(Opcodes.IFLT, out);
          mv.visitVarInsn(Opcodes.DLOAD, v); ldc(n.d2); mv.visitInsn(Opcodes.DCMPG);
          mv.visitJumpInsn(Opcodes.IFGE, out);
          expr(n.kids[1]); mv.visitJumpInsn(Opcodes.GOTO, end);
          mv.visitLabel(out);
          expr(n.kids[2]);
          mv.visitLabel(end);
        }
        case CLAMP -> { expr(n.kids[0]); ldc(n.d1); ldc(n.d2); mv.visitMethodInsn(Opcodes.INVOKESTATIC, SEG, "clamp", "(DDD)D", false); }
        case MULARG -> { expr(n.kids[0]); ldc(n.d1); mv.visitInsn(Opcodes.DMUL); }
        case ADDARG -> { expr(n.kids[0]); ldc(n.d1); mv.visitInsn(Opcodes.DADD); }
        case ABS -> { expr(n.kids[0]); mv.visitMethodInsn(Opcodes.INVOKESTATIC, "java/lang/Math", "abs", "(D)D", false); }
        case SQUARE -> { expr(n.kids[0]); mv.visitInsn(Opcodes.DUP2); mv.visitInsn(Opcodes.DMUL); }
        case CUBE -> {
          int v = local();
          expr(n.kids[0]); mv.visitVarInsn(Opcodes.DSTORE, v);
          mv.visitVarInsn(Opcodes.DLOAD, v); mv.visitVarInsn(Opcodes.DLOAD, v); mv.visitInsn(Opcodes.DMUL);
          mv.visitVarInsn(Opcodes.DLOAD, v); mv.visitInsn(Opcodes.DMUL);
        }
        case HALF_NEG, QUARTER_NEG -> {      // v > 0.0 ? v : v * factor
          int v = local(); Label scale = new Label(), end = new Label();
          expr(n.kids[0]); mv.visitVarInsn(Opcodes.DSTORE, v);
          mv.visitVarInsn(Opcodes.DLOAD, v); mv.visitInsn(Opcodes.DCONST_0); mv.visitInsn(Opcodes.DCMPL);
          mv.visitJumpInsn(Opcodes.IFLE, scale);
          mv.visitVarInsn(Opcodes.DLOAD, v); mv.visitJumpInsn(Opcodes.GOTO, end);
          mv.visitLabel(scale);
          mv.visitVarInsn(Opcodes.DLOAD, v); ldc(n.op == Op.HALF_NEG ? 0.5 : 0.25); mv.visitInsn(Opcodes.DMUL);
          mv.visitLabel(end);
        }
        case SQUEEZE -> { expr(n.kids[0]); mv.visitMethodInsn(Opcodes.INVOKESTATIC, SEG, "squeeze", "(D)D", false); }
        case NOISE -> {
          loadRef(n.ref);
          coordD("x"); ldc(n.d1); mv.visitInsn(Opcodes.DMUL);
          coordD("y"); ldc(n.d2); mv.visitInsn(Opcodes.DMUL);
          coordD("z"); ldc(n.d1); mv.visitInsn(Opcodes.DMUL);
          getValue();
        }
        case SHIFT_A, SHIFT_B, SHIFT_ALL -> {   // offsetNoise.getValue(a * 0.25, b * 0.25, c * 0.25) * 4.0
          loadRef(n.ref);
          String[] f = n.op == Op.SHIFT_A ? new String[]{"x", null, "z"} : n.op == Op.SHIFT_B ? new String[]{"z", "x", null} : new String[]{"x", "y", "z"};
          for (String c : f) {
            if (c == null) mv.visitInsn(Opcodes.DCONST_0); else coordD(c);
            ldc(0.25); mv.visitInsn(Opcodes.DMUL);
          }
          getValue();
          ldc(4.0); mv.visitInsn(Opcodes.DMUL);
        }
        case SHIFTED -> {
          loadRef(n.ref);
          coordD("x"); ldc(n.d1); mv.visitInsn(Opcodes.DMUL); expr(n.kids[0]); mv.visitInsn(Opcodes.DADD);
          coordD("y"); ldc(n.d2); mv.visitInsn(Opcodes.DMUL); expr(n.kids[1]); mv.visitInsn(Opcodes.DADD);
          coordD("z"); ldc(n.d1); mv.visitInsn(Opcodes.DMUL); expr(n.kids[2]); mv.visitInsn(Opcodes.DADD);
          getValue();
        }
        case YCLAMP -> {
          coordD("y"); ldc(n.d1); ldc(n.d2); ldc(n.d3); ldc(n.d4);
          mv.visitMethodInsn(Opcodes.INVOKESTATIC, SEG, "clampedMap", "(DDDDD)D", false);
        }
        case WEIRD -> {                      // d = mapper.get(input); d * Math.abs(noise.getValue(x / d, y / d, z / d))
          int d = local();
          loadRef(n.ref2); expr(n.kids[0]);
          mv.visitMethodInsn(Opcodes.INVOKEINTERFACE, "it/unimi/dsi/fastutil/doubles/Double2DoubleFunction", "get", "(D)D", true);
          mv.visitVarInsn(Opcodes.DSTORE, d);
          mv.visitVarInsn(Opcodes.DLOAD, d);
          loadRef(n.ref);
          for (String c : new String[]{"x", "y", "z"}) { coordD(c); mv.visitVarInsn(Opcodes.DLOAD, d); mv.visitInsn(Opcodes.DDIV); }
          getValue();
          mv.visitMethodInsn(Opcodes.INVOKESTATIC, "java/lang/Math", "abs", "(D)D", false);
          mv.visitInsn(Opcodes.DMUL);
        }
        case BLEND -> {
          mv.visitVarInsn(Opcodes.ALOAD, 0); expr(n.kids[0]);
          mv.visitMethodInsn(Opcodes.INVOKEVIRTUAL, SEG, "blend", "(D)D", false);
        }
        case SPLINE -> {
          mv.visitVarInsn(Opcodes.ALOAD, 0); loadRef(n.ref);
          mv.visitMethodInsn(Opcodes.INVOKEVIRTUAL, SEG, "spline", "(L" + RSPLINE + ";)F", false);
          mv.visitInsn(Opcodes.F2D);
        }
        case LEAF -> {
          loadRef(n.ref);
          mv.visitVarInsn(Opcodes.ALOAD, 0);
          mv.visitMethodInsn(Opcodes.INVOKEVIRTUAL, SEG, "c", "()" + CTX, false);
          mv.visitMethodInsn(Opcodes.INVOKEINTERFACE, DF, "compute", "(" + CTX + ")D", true);
        }
        case INTERP -> {
          mv.visitVarInsn(Opcodes.ALOAD, 0); pushInt(n.ref);
          mv.visitMethodInsn(Opcodes.INVOKEVIRTUAL, SEG, "interp", "(I)D", false);
        }
      }
    }
  }
}
