// Evaluates Climate.Sampler.sample(qx, qy, qz) in Blood (terrain.blood probe).
// 2D climate functions (and 2D + YClampedGradient, like Overworld depth) are evaluated ONCE per 4x4 chunk column (16 points instead of 1,536).
// Any general 3D function is lazily batched per 4x4x4 quart section (64 points). Compiled programs are cached by structural graph signature so
// per-chunk NoiseChunk.cachedClimateSampler() instances reuse the same proved program without recompiling.
package mchyper.bridge;

import java.lang.reflect.Method;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import mchyper.agent.Log;
import mchyper.bridge.TerrainGraph.Node;
import mchyper.bridge.TerrainGraph.Program;
import mchyper.bridge.TerrainGraph.Signature;
import mchyper.bridge.TerrainGraph.Unsupported;
import mchyper.bridge.TerrainNative.Mem;

public final class BiomeSampler {
    public static final String ID = "worldgen-chunks.biome-sampler";
    private static final Shadow SHADOW = Shadow.of(ID);
    private static final Object UNUSABLE = new Object();
    private static final int CAP2 = 16, CAP3 = 64;
    private static final int KIND_2D = 0, KIND_2D_YGRAD = 1, KIND_3D = 2;
    private static final String[] FIELDS = {"temperature", "humidity", "continentalness", "erosion", "depth", "weirdness"};
    private static final Map<Signature, Compiled> CACHE = new ConcurrentHashMap<Signature, Compiled>();
    private static volatile Method[] fieldGetters;

    private BiomeSampler() {}

    private static final class Compiled {
        final Program p2, p3;
        final int k0, k1, k2, k3, k4, k5;
        final int[] kind;      // KIND_2D, KIND_2D_YGRAD, or KIND_3D for each of the 6 fields
        final int[] reg;       // register base in p2 (for 2D / 2D_YGRAD) or p3 (for 3D)
        final double[] yg0, yg1, yg2, yg3, yg4, yg5;

        Compiled(Program p2, Program p3, int[] kind, int[] reg, double[][] yg) {
            this.p2 = p2;
            this.p3 = p3;
            this.kind = kind;
            this.k0 = kind[0]; this.k1 = kind[1]; this.k2 = kind[2];
            this.k3 = kind[3]; this.k4 = kind[4]; this.k5 = kind[5];
            this.reg = reg;
            this.yg0 = yg[0]; this.yg1 = yg[1]; this.yg2 = yg[2];
            this.yg3 = yg[3]; this.yg4 = yg[4]; this.yg5 = yg[5];
        }
    }

    private static final class Scratch {
        Compiled compiled;
        int sx2, sz2;
        boolean valid2;
        int sx3, sy3, sz3;
        boolean valid3;
        int lastSx = Integer.MIN_VALUE, lastSz;
        final double[] v2 = new double[6 * CAP2];
        final long[] q2 = new long[6 * CAP2];
        final long[] q3 = new long[6 * CAP3];
        /** [0..5] = quantized climate parameters, [6] = 1L when shadow verification must run on this call. */
        final long[] vals = new long[7];
        Mem m2, w2, m3, w3;
        final Mem g2 = Mem.of(new int[]{CAP2, 0, 0, 0, 4, 8, 0, 0});
        final Mem g3 = Mem.of(new int[]{CAP3, 0, 0, 0, 4, 8, 0, 0});

        void ensure2(Program p) {
            if (m2 == null || m2.n < p.doubles) m2 = new Mem(Math.max(p.doubles, 512), 8);
            if (w2 == null || w2.n < p.ints) w2 = new Mem(Math.max(p.ints, 128), 4);
        }

        void ensure3(Program p) {
            if (m3 == null || m3.n < p.doubles) m3 = new Mem(Math.max(p.doubles, 2048), 8);
            if (w3 == null || w3.n < p.ints) w3 = new Mem(Math.max(p.ints, 512), 4);
        }
    }

    private static final ThreadLocal<Scratch> SCRATCH = new ThreadLocal<Scratch>() {
        @Override protected Scratch initialValue() { return new Scratch(); }
    };

    private static double clampedMap(double v, double[] k) {
        double t = (v - k[0]) / (k[1] - k[0]);
        return t < 0.0 ? k[2] : t > 1.0 ? k[3] : k[2] + t * (k[3] - k[2]);
    }

    private static long quantize(double d) { return (long) ((float) d * 10000.0F); }

    private static long fieldVal(int kind, int f, int idx2, int idx3, double by, double[] yg, Scratch sc) {
        if (kind == KIND_2D) return sc.q2[f * CAP2 + idx2];
        if (kind == KIND_2D_YGRAD) return quantize(sc.v2[f * CAP2 + idx2] + clampedMap(by, yg));
        return sc.q3[f * CAP3 + idx3];
    }

    /** Returns thread-local long[7] ([0..5] = TargetPoint args, [6] = 1L to shadow-check), or null when stock must run. */
    public static long[] sample(ClimateSampler sampler, int qx, int qy, int qz) {
        if (!NativeLib.loaded() || SHADOW.disabled()) return null;
        Object c = sampler.mchyper$compiled();
        if (c == null) c = compile(sampler);
        if (c == UNUSABLE) return null;
        Compiled comp = (Compiled) c;
        int sx = qx >> 2, sz = qz >> 2;
        Scratch sc = SCRATCH.get();
        if (sc.compiled != comp) {
            sc.compiled = comp;
            sc.valid2 = sc.valid3 = false;
            sc.lastSx = sx;
            sc.lastSz = sz;
            return null;
        }
        if (comp.p2 != null && (!sc.valid2 || sc.sx2 != sx || sc.sz2 != sz)) {
            if (sc.lastSx != sx || sc.lastSz != sz) {
                sc.lastSx = sx;
                sc.lastSz = sz;
                sc.valid2 = sc.valid3 = false;
                return null;
            }
            if (!fill2(comp, sc, sx, sz)) {
                SHADOW.fallback();
                return null;
            }
        }
        if (comp.p3 != null) {
            int sy = qy >> 2;
            if (!sc.valid3 || sc.sx3 != sx || sc.sy3 != sy || sc.sz3 != sz) {
                if (!fill3(comp, sc, sx, sy, sz)) {
                    SHADOW.fallback();
                    return null;
                }
            }
        }
        int idx2 = ((qx & 3) << 2) | (qz & 3);
        int idx3 = comp.p3 != null ? (((qx & 3) << 4) | ((qy & 3) << 2) | (qz & 3)) : 0;
        double by = qy << 2;
        long[] vals = sc.vals;
        vals[0] = fieldVal(comp.k0, 0, idx2, idx3, by, comp.yg0, sc);
        vals[1] = fieldVal(comp.k1, 1, idx2, idx3, by, comp.yg1, sc);
        vals[2] = fieldVal(comp.k2, 2, idx2, idx3, by, comp.yg2, sc);
        vals[3] = fieldVal(comp.k3, 3, idx2, idx3, by, comp.yg3, sc);
        vals[4] = fieldVal(comp.k4, 4, idx2, idx3, by, comp.yg4, sc);
        vals[5] = fieldVal(comp.k5, 5, idx2, idx3, by, comp.yg5, sc);
        vals[6] = SHADOW.sample() ? 1L : 0L;
        return vals;
    }

    /** 1-in-64 shadow verification: compares Blood's TargetPoint against stock sample(). */
    public static Object check(ClimateSampler sampler, int qx, int qy, int qz, Object got) {
        Object want = sampler.mchyper$stock(qx, qy, qz);
        SHADOW.verified();
        if (!got.equals(want)) {
            SHADOW.mismatch("at quart (" + qx + "," + qy + "," + qz + "): Blood " + got + ", game " + want);
            return want;
        }
        return want;
    }

    private static boolean fill2(Compiled comp, Scratch sc, int sx, int sz) {
        Program p = comp.p2;
        sc.ensure2(p);
        Mem m = sc.m2, w = sc.w2, g = sc.g2;
        int bx = sx << 4, bz = sz << 4;
        for (int dx = 0, idx = 0; dx < 4; dx++) {
            double x = bx + (dx << 2);
            for (int dz = 0; dz < 4; dz++, idx++) {
                m.b.putDouble(idx * 8, x);
                m.b.putDouble((CAP2 + idx) * 8, 0.0);
                m.b.putDouble((2 * CAP2 + idx) * 8, bz + (dz << 2));
            }
        }
        long ok = TerrainNative.probe(g.at, g.n, p.code.at, p.code.n, p.k.at, p.k.n, p.regions.at, p.regions.n,
            p.noise.at, p.noise.n, p.tab.at, p.tab.n, p.perm.at, p.perm.n, p.sp.at, p.sp.n, p.sf.at, p.sf.n,
            CAP2, m.at, m.n, w.at, w.n);
        if (ok == 0) return false;
        for (int f = 0; f < 6; f++) {
            int k = comp.kind[f];
            if (k == KIND_3D) continue;
            int r = comp.reg[f], base = f * CAP2;
            if (k == KIND_2D) {
                for (int i = 0; i < CAP2; i++) sc.q2[base + i] = quantize(m.b.getDouble((r + i) * 8));
            } else {
                for (int i = 0; i < CAP2; i++) sc.v2[base + i] = m.b.getDouble((r + i) * 8);
            }
        }
        sc.sx2 = sx;
        sc.sz2 = sz;
        sc.valid2 = true;
        return true;
    }

    private static boolean fill3(Compiled comp, Scratch sc, int sx, int sy, int sz) {
        Program p = comp.p3;
        sc.ensure3(p);
        Mem m = sc.m3, w = sc.w3, g = sc.g3;
        int bx = sx << 4, by = sy << 4, bz = sz << 4;
        for (int dx = 0, idx = 0; dx < 4; dx++) {
            double x = bx + (dx << 2);
            for (int dy = 0; dy < 4; dy++) {
                double y = by + (dy << 2);
                for (int dz = 0; dz < 4; dz++, idx++) {
                    m.b.putDouble(idx * 8, x);
                    m.b.putDouble((CAP3 + idx) * 8, y);
                    m.b.putDouble((2 * CAP3 + idx) * 8, bz + (dz << 2));
                }
            }
        }
        long ok = TerrainNative.probe(g.at, g.n, p.code.at, p.code.n, p.k.at, p.k.n, p.regions.at, p.regions.n,
            p.noise.at, p.noise.n, p.tab.at, p.tab.n, p.perm.at, p.perm.n, p.sp.at, p.sp.n, p.sf.at, p.sf.n,
            CAP3, m.at, m.n, w.at, w.n);
        if (ok == 0) return false;
        for (int f = 0; f < 6; f++) {
            if (comp.kind[f] != KIND_3D) continue;
            int r = comp.reg[f], base = f * CAP3;
            for (int i = 0; i < CAP3; i++) sc.q3[base + i] = quantize(m.b.getDouble((r + i) * 8));
        }
        sc.sx3 = sx;
        sc.sy3 = sy;
        sc.sz3 = sz;
        sc.valid3 = true;
        return true;
    }

    private static Method[] getters(Class<?> sc) throws Exception {
        Method[] m = fieldGetters;
        if (m != null) return m;
        m = new Method[6];
        for (int i = 0; i < 6; i++) m[i] = sc.getMethod(FIELDS[i]);
        return fieldGetters = m;
    }

    private static synchronized Object compile(ClimateSampler sampler) {
        Object existing = sampler.mchyper$compiled();
        if (existing != null) return existing;
        try {
            Method[] gm = getters(sampler.getClass());
            Object[] fns = new Object[6];
            boolean allFlatCached = true;
            for (int i = 0; i < 6; i++) {
                fns[i] = gm[i].invoke(sampler);
                if (!fns[i].getClass().getName().endsWith("NoiseChunk$FlatCache")) allFlatCached = false;
            }
            if (allFlatCached) {
                // NoiseChunk.cachedClimateSampler already pre-caches 2D flat arrays in Java; skip JNI + shadow overhead.
                sampler.mchyper$compiled(UNUSABLE);
                return UNUSABLE;
            }
            TerrainGraph gAll = new TerrainGraph();
            Node[] roots = new Node[6];
            for (int i = 0; i < 6; i++) roots[i] = gAll.read(fns[i]);
            Signature sig = gAll.signature(roots);
            Compiled cached = CACHE.get(sig);
            if (cached != null) {
                sampler.mchyper$compiled(cached);
                return cached;
            }
            gAll.proveQuartRoots(roots, 64);

            TerrainGraph g2 = new TerrainGraph(), g3 = new TerrainGraph();
            int[] kind = new int[6];
            Node[] r2 = new Node[6], r3 = new Node[6];
            double[][] yg = new double[6][];
            int n2 = 0, n3 = 0;
            for (int i = 0; i < 6; i++) {
                Node r = roots[i];
                if (!r.y) {
                    kind[i] = KIND_2D;
                    r2[i] = g2.read(fns[i]);
                    n2++;
                } else if (r.op == TerrainGraph.ADD && r.in.length == 2 && !r.in[0].y && r.in[1].op == TerrainGraph.YGRAD) {
                    kind[i] = KIND_2D_YGRAD;
                    r2[i] = g2.read(r.in[0].stock);
                    yg[i] = r.in[1].k;
                    n2++;
                } else if (r.op == TerrainGraph.ADD && r.in.length == 2 && !r.in[1].y && r.in[0].op == TerrainGraph.YGRAD) {
                    kind[i] = KIND_2D_YGRAD;
                    r2[i] = g2.read(r.in[1].stock);
                    yg[i] = r.in[0].k;
                    n2++;
                } else {
                    kind[i] = KIND_3D;
                    r3[i] = g3.read(fns[i]);
                    n3++;
                }
            }
            Program p2 = n2 > 0 ? g2.flat(CAP2) : null;
            Program p3 = n3 > 0 ? g3.flat(CAP3) : null;
            int[] reg = new int[6];
            for (int i = 0; i < 6; i++) reg[i] = kind[i] == KIND_3D ? p3.result[r3[i].id] : p2.result[r2[i].id];

            Compiled comp = new Compiled(p2, p3, kind, reg, yg);
            CACHE.put(sig, comp);
            sampler.mchyper$compiled(comp);
            Log.info(ID + ": compiled 6 climate density functions (" + n2 + " 2D@16/chunk, " + n3 + " 3D@64/section), proved bit-exact at 64 points");
            return comp;
        } catch (Unsupported u) {
            Log.info(ID + " stays stock: " + u.getMessage());
            sampler.mchyper$compiled(UNUSABLE);
            return UNUSABLE;
        } catch (Throwable t) {
            Log.info(ID + " stays stock: " + t);
            sampler.mchyper$compiled(UNUSABLE);
            return UNUSABLE;
        }
    }
}
