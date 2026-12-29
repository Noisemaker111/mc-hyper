// Evaluates Climate.Sampler.sample(qx, qy, qz) in Blood (terrain.blood probe) by lazily batching each 4x4x4 quart section (64 points) in one SIMD call.
// Every sampler's six density functions are proved bit-exact against the game's compute() at 512 random points before use; any unknown or differing function stays stock.
package mchyper.bridge;

import java.lang.invoke.*;
import java.lang.reflect.Constructor;
import mchyper.agent.Log;
import mchyper.bridge.TerrainGraph.Node;
import mchyper.bridge.TerrainGraph.Program;
import mchyper.bridge.TerrainGraph.Unsupported;
import mchyper.bridge.TerrainNative.Mem;

public final class BiomeSampler {
    public static final String ID = "worldgen-chunks.biome-sampler";
    private static final Shadow SHADOW = Shadow.of(ID);
    private static final Object UNUSABLE = new Object();
    private static final int CAP = 64;
    private static final String[] FIELDS = {"temperature", "humidity", "continentalness", "erosion", "depth", "weirdness"};

    private BiomeSampler() {}

    private static final class Compiled {
        final Program p;
        final int r0, r1, r2, r3, r4, r5;
        final MethodHandle makeTarget;

        Compiled(Program p, int[] r, MethodHandle makeTarget) {
            this.p = p;
            this.r0 = r[0]; this.r1 = r[1]; this.r2 = r[2]; this.r3 = r[3]; this.r4 = r[4]; this.r5 = r[5];
            this.makeTarget = makeTarget;
        }
    }

    private static final class Scratch {
        Compiled compiled;
        int sx, sy, sz;
        boolean valid;
        int lastSx = Integer.MIN_VALUE, lastSy, lastSz;
        final Object[] points = new Object[CAP];
        Mem m, w;
        final Mem g = Mem.of(new int[]{CAP, 0, 0, 0, 4, 8, 0, 0});

        void ensure(Program p) {
            if (m == null || m.n < p.doubles) m = new Mem(Math.max(p.doubles, 2048), 8);
            if (w == null || w.n < p.ints) w = new Mem(Math.max(p.ints, 512), 4);
        }
    }

    private static final ThreadLocal<Scratch> SCRATCH = new ThreadLocal<Scratch>() {
        @Override protected Scratch initialValue() { return new Scratch(); }
    };

    /** Returns the TargetPoint for (qx, qy, qz), or null when the game's own sample() must run. */
    public static Object sample(ClimateSampler sampler, int qx, int qy, int qz) {
        if (!NativeLib.loaded() || SHADOW.disabled()) return null;
        Object c = sampler.mchyper$compiled();
        if (c == null) c = compile(sampler);
        if (c == UNUSABLE) return null;
        Compiled comp = (Compiled) c;
        int sx = qx >> 2, sy = qy >> 2, sz = qz >> 2;
        Scratch sc = SCRATCH.get();
        if (sc.valid && sc.compiled == comp && sc.sx == sx && sc.sy == sy && sc.sz == sz) {
            Object got = sc.points[((qx & 3) << 4) | ((qy & 3) << 2) | (qz & 3)];
            return finish(sampler, qx, qy, qz, got);
        }
        if (sc.compiled == comp && sc.lastSx == sx && sc.lastSy == sy && sc.lastSz == sz) {
            if (!fill(comp, sc, sx, sy, sz)) {
                SHADOW.fallback();
                return null;
            }
            Object got = sc.points[((qx & 3) << 4) | ((qy & 3) << 2) | (qz & 3)];
            return finish(sampler, qx, qy, qz, got);
        }
        // First call in a section: let stock answer so isolated single-point queries never pay for 64 points.
        sc.compiled = comp;
        sc.lastSx = sx;
        sc.lastSy = sy;
        sc.lastSz = sz;
        sc.valid = false;
        return null;
    }

    private static Object finish(ClimateSampler sampler, int qx, int qy, int qz, Object got) {
        if (!SHADOW.sample()) return got;
        Object want = sampler.mchyper$stock(qx, qy, qz);
        SHADOW.verified();
        if (!got.equals(want)) {
            SHADOW.mismatch("at quart (" + qx + "," + qy + "," + qz + "): Blood " + got + ", game " + want);
            return want;
        }
        return want;
    }

    private static boolean fill(Compiled comp, Scratch sc, int sx, int sy, int sz) {
        Program p = comp.p;
        sc.ensure(p);
        Mem m = sc.m, w = sc.w, g = sc.g;
        int bx = sx << 4, by = sy << 4, bz = sz << 4;
        for (int dx = 0, idx = 0; dx < 4; dx++) {
            double x = bx + (dx << 2);
            for (int dy = 0; dy < 4; dy++) {
                double y = by + (dy << 2);
                for (int dz = 0; dz < 4; dz++, idx++) {
                    m.b.putDouble(idx * 8, x);
                    m.b.putDouble((CAP + idx) * 8, y);
                    m.b.putDouble((2 * CAP + idx) * 8, bz + (dz << 2));
                }
            }
        }
        long ok = TerrainNative.probe(g.at, g.n, p.code.at, p.code.n, p.k.at, p.k.n, p.regions.at, p.regions.n,
            p.noise.at, p.noise.n, p.tab.at, p.tab.n, p.perm.at, p.perm.n, p.sp.at, p.sp.n, p.sf.at, p.sf.n,
            CAP, m.at, m.n, w.at, w.n);
        if (ok == 0) return false;
        try {
            MethodHandle mk = comp.makeTarget;
            int r0 = comp.r0, r1 = comp.r1, r2 = comp.r2, r3 = comp.r3, r4 = comp.r4, r5 = comp.r5;
            for (int i = 0; i < CAP; i++) {
                long t = (long) ((float) m.b.getDouble((r0 + i) * 8) * 10000.0F);
                long h = (long) ((float) m.b.getDouble((r1 + i) * 8) * 10000.0F);
                long c = (long) ((float) m.b.getDouble((r2 + i) * 8) * 10000.0F);
                long e = (long) ((float) m.b.getDouble((r3 + i) * 8) * 10000.0F);
                long d = (long) ((float) m.b.getDouble((r4 + i) * 8) * 10000.0F);
                long wd = (long) ((float) m.b.getDouble((r5 + i) * 8) * 10000.0F);
                sc.points[i] = mk.invokeExact(t, h, c, e, d, wd);
            }
        } catch (Throwable t) {
            return false;
        }
        sc.sx = sx;
        sc.sy = sy;
        sc.sz = sz;
        sc.valid = true;
        return true;
    }

    private static synchronized Object compile(ClimateSampler sampler) {
        Object existing = sampler.mchyper$compiled();
        if (existing != null) return existing;
        try {
            TerrainGraph g = new TerrainGraph();
            Node[] roots = new Node[6];
            Class<?> sc = sampler.getClass();
            for (int i = 0; i < 6; i++) roots[i] = g.read(sc.getMethod(FIELDS[i]).invoke(sampler));
            g.prove();
            Program p = g.flat(CAP);
            int[] regs = new int[6];
            for (int i = 0; i < 6; i++) regs[i] = p.result[roots[i].id];
            Class<?> target = Class.forName("net.minecraft.world.level.biome.Climate$TargetPoint", false, sampler.getClass().getClassLoader());
            Constructor<?> ctor = target.getDeclaredConstructor(long.class, long.class, long.class, long.class, long.class, long.class);
            MethodHandle mk = MethodHandles.publicLookup().unreflectConstructor(ctor)
                .asType(MethodType.methodType(Object.class, long.class, long.class, long.class, long.class, long.class, long.class));
            Compiled comp = new Compiled(p, regs, mk);
            sampler.mchyper$compiled(comp);
            Log.info(ID + ": compiled 6 climate density functions (" + p.nodeCount + " nodes, " + p.instructions + " ops), proved bit-exact at 512 points");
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
