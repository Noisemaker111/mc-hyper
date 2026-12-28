// "How high is the ground here?" before there is any: structures ask the generator for the first block from the top of a column (getBaseHeight), and the game
// builds a small chunk's worth of terrain maths for each. Here Blood makes the 4x4 columns of the cell at once, from the top down until all have ground, with
// the tables of the terrain fill (bridge/Terrain), and the answers are kept: they depend on nothing but the seed.
package mchyper.bridge;

import java.lang.reflect.*;
import java.nio.ByteBuffer;
import java.util.*;
import java.util.concurrent.locks.ReentrantLock;
import java.util.function.Predicate;
import java.util.function.Supplier;
import mchyper.agent.Log;
import mchyper.bridge.TerrainGraph.Unsupported;
import mchyper.bridge.TerrainNative.Mem;

final class Heights {
    static final Shadow SHADOW = Shadow.of("worldgen-chunks.column-height");
    private static final String P = "net.minecraft.world.level.levelgen.";
    /** Cells of one look: 128 blocks of a normal world. */
    private static final int LOOK = 16, KEPT = 4096, CHUNKS = 16, NONE = Integer.MIN_VALUE;
    static volatile String refused;
    /** What Blood says of a sampled column, until the game has answered too. */
    private static final ThreadLocal<OptionalInt> EXPECTED = new ThreadLocal<OptionalInt>();

    static void refuse(String why) { if (refused == null) { refused = why; Log.info(SHADOW.id + " stays stock: " + why); } }

    private final ReentrantLock lock = new ReentrantLock();
    private final Terrain.World w;
    private final Object generator, random, settings, noise, router, factory;
    private final Constructor<?> aquifer, chunkPos;
    private final int low, tall, side, columns, blocks, flats, corners;
    private final Scratch s = new Scratch();
    private final Object defaultBlock;

    /** One cell's answers per column: highest block that is not air, its id, and highest solid one. */
    private static final class Cell { long key; int[] top, solid; byte[] id; }
    private final Cell[] cells = new Cell[KEPT];

    private static final class Scratch { ByteBuffer b; long at; byte[] ids; }
    /** A chunk's fluid levels, as far as they were asked for. */
    private static final class Fluids { long key; Object aquifer; Terrain.Scratch s; }
    private final Fluids[] fluids = new Fluids[CHUNKS];
    private int next;
    private final Terrain.Scratch shared = new Terrain.Scratch();
    private final Map<Object, Boolean> tests = new IdentityHashMap<Object, Boolean>();

    private Heights(Terrain.World w, Object generator, Object random) throws Exception {
        this.w = w; this.generator = generator; this.random = random;
        settings = TerrainGraph.call(Terrain.field(generator, "settings"), "value");
        defaultBlock = TerrainGraph.call(settings, "defaultBlock");
        router = TerrainGraph.call(random, "router");
        factory = TerrainGraph.call(random, "aquiferRandom");
        Object size = Terrain.field(w.first, "noiseSettings"), picker = ((Supplier<?>) Terrain.field(generator, "globalFluidPicker")).get();
        w.first = null;
        if (picker != w.picker) throw new Unsupported("the generator has another fluid picker than its chunks");
        low = (Integer) TerrainGraph.call(size, "minY"); tall = (Integer) TerrainGraph.call(size, "height");
        ClassLoader l = generator.getClass().getClassLoader();
        Object marker = Class.forName(P + "DensityFunctions$BeardifierMarker", true, l).getEnumConstants()[0];
        Object blender = Terrain.emptyBlender(Class.forName(P + "blending.Blender", true, l));
        Constructor<?> chunk = only(Class.forName(P + "NoiseChunk", true, l));
        // asked for nothing but the rough surface height at a place, which no NoiseChunk's own position changes
        noise = chunk.newInstance(w.cellsXZ, random, 0, 0, size, marker, settings, picker, blender);
        aquifer = w.aquifer ? only(Class.forName(P + "Aquifer$NoiseBasedAquifer", true, l)) : null;
        chunkPos = Class.forName("net.minecraft.world.level.ChunkPos", true, l).getConstructor(int.class, int.class);
        side = w.cellW / 4 + 1;
        columns = w.cellW * w.cellW;
        blocks = columns * w.cellH * LOOK;
        flats = Math.max(1, w.program.flatCount * side * side);
        corners = Math.max(1, w.program.cornerCount * 4 * (LOOK + 1));
        long bytes = ((long) flats + corners + w.program.doubles + blocks) * 8 + w.program.ints * 4L + blocks + LOOK;
        s.b = ByteBuffer.allocateDirect((int) bytes + 64).order(java.nio.ByteOrder.nativeOrder());
        s.at = (Native.address(s.b) + 63) & -64L;
        s.ids = new byte[blocks];
        shared.g = new Mem(16, 4);
        shared.columns = new Mem(TerrainGraph.COLUMNS * 2, 4);
        shared.levels = new Mem(TerrainGraph.COLUMNS, 4);
        shared.keep = new Mem(w.program.surfaceValues, 8);
    }

    private static Constructor<?> only(Class<?> c) {
        Constructor<?>[] all = c.getDeclaredConstructors();
        if (all.length != 1) throw new Unsupported(c.getName() + " has " + all.length + " constructors");
        all[0].setAccessible(true);
        return all[0];
    }

    /** One above the first block from the top that `want` takes, empty when there is none; null leaves it to the game. */
    static OptionalInt ask(Object generator, Object accessor, Object random, int x, int z, Predicate<Object> want) {
        if (refused != null || SHADOW.disabled()) return null;
        Object known = Terrain.WORLDS.get(random);
        if (!(known instanceof Terrain.World)) return null; // no terrain was made yet, or Blood does not make it
        Terrain.World w = (Terrain.World) known;
        try {
            Heights h = w.heights;
            if (h == null) synchronized (w) {
                h = w.heights;
                if (h == null) w.heights = h = new Heights(w, generator, random);
            }
            if (h.generator != generator || !h.lock.tryLock()) { SHADOW.fallback(); return null; }
            OptionalInt r;
            try { r = h.height(accessor, x, z, want); } finally { h.lock.unlock(); }
            if (r == null) { SHADOW.fallback(); return null; }
            if (!SHADOW.sample()) return r;
            EXPECTED.set(r);
        } catch (Throwable t) { refuse(t instanceof Unsupported ? t.getMessage() : String.valueOf(t)); }
        return null;
    }

    /** The game's own answer passes through here. */
    static OptionalInt seen(OptionalInt game, int x, int z) {
        OptionalInt ours = EXPECTED.get();
        if (ours == null) return game;
        EXPECTED.remove();
        SHADOW.verified();
        if (!ours.equals(game)) SHADOW.mismatch("height at " + x + " " + z + ": game " + game + ", Blood " + ours);
        return game;
    }

    private OptionalInt height(Object accessor, int x, int z, Predicate<Object> want) throws Throwable {
        Object all = TerrainGraph.call(settings, "noiseSettings");
        int bottom = (Integer) TerrainGraph.call(accessor, "getMinBuildHeight"), top = bottom + (Integer) TerrainGraph.call(accessor, "getHeight"), min = (Integer) TerrainGraph.call(all, "minY");
        if (Math.max(min, bottom) != low || Math.min(min + (Integer) TerrainGraph.call(all, "height"), top) != low + tall) return null; // asked for a world of another height
        Boolean plain = tests.get(want);
        if (plain == null) {
            plain = !want.test(w.states[0]) && want.test(defaultBlock);
            for (int i = 2; i < 8; i++) if (w.states[i] != null) plain &= want.test(w.states[i]);
            if (tests.size() < 64) tests.put(want, plain);
        }
        if (!plain) return null;
        int cx = Math.floorDiv(x, w.cellW), cz = Math.floorDiv(z, w.cellW), c = Math.floorMod(x, w.cellW) * w.cellW + Math.floorMod(z, w.cellW);
        long key = (long) cx << 32 | cz & 0xFFFFFFFFL;
        int slot = (int) ((key * 0x9E3779B97F4A7C15L) >>> 52) & KEPT - 1;
        Cell e = cells[slot];
        if (e == null || e.key != key) cells[slot] = e = make(key, cx, cz);
        int y = e.top[c];
        if (y == NONE) return OptionalInt.empty();
        if (e.id[c] != 1 && !want.test(w.states[e.id[c]])) {
            for (int i = 8; i < 128 && w.states[i] != null; i++) if (want.test(w.states[i])) return null; // wants some fluids and not others
            y = e.solid[c];
        }
        return y == NONE ? OptionalInt.empty() : OptionalInt.of(y + 1);
    }

    private Cell make(long key, int cx, int cz) throws Throwable {
        Cell e = new Cell();
        e.key = key;
        e.top = new int[columns]; e.solid = new int[columns]; e.id = new byte[columns];
        Arrays.fill(e.top, NONE); Arrays.fill(e.solid, NONE);
        int x0 = cx * w.cellW, z0 = cz * w.cellW, left = columns;
        for (int hi = w.cellsY; hi > 0 && left > 0; ) {
            int k = Math.min(LOOK, hi), y0 = (w.minCellY + hi - k) * w.cellH;
            look(x0, y0, z0, k);
            for (int n = 0, i = 0; n < k * w.cellH && left > 0; n++) for (int c = 0; c < columns; c++, i++) {
                int id = s.ids[i] & 127;
                if (id == 0 || e.solid[c] != NONE) continue;
                int y = y0 + k * w.cellH - 1 - n;
                if (e.top[c] == NONE) { e.top[c] = y; e.id[c] = (byte) id; }
                if (id < 8) { e.solid[c] = y; left--; }
            }
            hi -= k;
        }
        return e;
    }

    /** Blood's blocks of the cell's columns over `k` cells from y0 up, into s.ids in the fill loop's order. */
    private void look(int x0, int y0, int z0, int k) throws Throwable {
        TerrainGraph.Program p = w.program;
        int n = columns * w.cellH * k, ny = k + 1;
        long fl = s.at, co = fl + flats * 8L, m = co + corners * 8L, de = m + p.doubles * 8L, wi = de + blocks * 8L, id = wi + p.ints * 4L, ki = id + blocks;
        int[] g = {p.cap, x0 >> 2, z0 >> 2, side, w.cellW, w.cellH, 2, ny, 1, 1, k, x0, y0, z0, p.blockCoords ? 1 : 0, 0};
        for (int i = 0; i < 16; i++) shared.g.b.putInt(i * 4, g[i]);
        if (shared.have == null) shared.have = new Mem(4 * (LOOK + 1), 1);
        for (int i = 0; i < 4 * ny; i++) shared.have.b.put(i, (byte) 0);
        TerrainNative.done(TerrainNative.density(shared.g.at, 16, p.code.at, p.code.n, p.k.at, p.k.n, p.regions.at, p.regions.n, p.noise.at, p.noise.n, p.tab.at, p.tab.n, p.perm.at, p.perm.n,
            p.sp.at, p.sp.n, p.sf.at, p.sf.n, p.outs.at, p.outs.n, de, 0, p.sign.at, 6, p.sure.at, 2, fl, flats, co, corners, shared.have.at, 4 * ny, m, p.doubles, wi, p.ints, de, n, ki, k));
        int slots = 0, below = w.minCellY * w.cellH - 1;
        Terrain.Scratch f = shared;
        if (w.aquifer) {
            Fluids a = fluids(x0 >> 4, z0 >> 4);
            f = a.s;
            slots = Terrain.levels(w, noise, a.aquifer, f, below, de, n, ki, k, m, wi, true);
        } else if (f.q == null) f.q = new Mem(6, 4);
        TerrainNative.done(TerrainNative.blocks(shared.g.at, 16, p.code.at, p.code.n, p.k.at, p.k.n, p.regions.at, p.regions.n, p.noise.at, p.noise.n, p.tab.at, p.tab.n, p.perm.at, p.perm.n,
            p.sp.at, p.sp.n, p.sf.at, p.sf.n, p.outs.at, p.outs.n, fl, flats, co, corners, shared.have.at, 4 * ny, m, p.doubles, wi, p.ints, de, n, ki, k, p.result[0], f.q.at, w.aquifer ? 6 : 0, below,
            f.centre == null ? f.q.at : f.centre.at, slots * 3L, f.status == null ? f.q.at : f.status.at, slots * 2L, w.global.at, w.global.n, w.flagMem.at, w.flagMem.n,
            w.ore.at, 0, w.seeds.at, 0, w.aquifer ? p.top[4] : 0, id, n));
        ByteBuffer d = s.b.duplicate();
        d.position((int) (id - Native.address(s.b)));
        d.get(s.ids, 0, n);
    }

    private Fluids fluids(int cx, int cz) throws Exception {
        long key = (long) cx << 32 | cz & 0xFFFFFFFFL;
        for (Fluids f : fluids) if (f != null && f.key == key) return f;
        Map<?, ?> surface = (Map<?, ?>) Terrain.field(noise, "preliminarySurfaceLevel");
        if (surface.size() > 50000) surface.clear();
        Fluids f = fluids[next];
        if (f == null) {
            fluids[next] = f = new Fluids();
            f.s = new Terrain.Scratch();
            f.s.g = shared.g; f.s.columns = shared.columns; f.s.levels = shared.levels; f.s.keep = shared.keep;
        }
        next = (next + 1) % CHUNKS;
        f.key = key;
        f.s.fresh = true;
        f.aquifer = aquifer.newInstance(noise, chunkPos.newInstance(cx, cz), router, factory, low, tall, w.picker);
        return f;
    }
}
