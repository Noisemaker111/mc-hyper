// What the patched terrain fill calls: one Blood pass names every block of a chunk, then the game's own loop places them. A chunk this cannot do exactly gets null and stock code.
package mchyper.bridge;

import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.lang.reflect.*;
import java.nio.ByteBuffer;
import java.nio.DoubleBuffer;
import java.util.*;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicLong;
import mchyper.agent.Log;
import mchyper.bridge.TerrainGraph.Unsupported;
import mchyper.bridge.TerrainNative.Mem;

public final class Terrain {
    public static final String ID = "worldgen-chunks.terrain";
    private static final Shadow SHADOW = Shadow.of(ID);
    /** Chunks that run both ways and are compared block by block: the first ones, then one in EVERY. The game's way takes ten times as long, so one in 64 would be an eighth of all the work. */
    private static final int WARMUP = 8, EVERY = 256;
    private static final AtomicLong CHUNKS = new AtomicLong();

    /** True: the game's per-block calls are skipped and blocks come from {@link #next}. False: stock runs and is compared. */
    public final boolean live;
    /** What each id is; null stands for {@link #block}, the generator's default. */
    public final Object[] states;
    public final Object block;
    /** The lowest block, how many blocks high, and the cells' size. */
    public final int minY, rows, cellW, cellH;
    /** Whether mods hook the game's block rule, and must be asked for every block. */
    public final boolean hooked;
    /** Set by {@link Fills}: the chunk was all air when its filling began. */
    public boolean untouched;
    private final World world;
    private final Scratch room;
    /** The blocks for the game's own loop; until {@link #ids} they are only in Blood's memory. */
    private byte[] ids;
    private final int blocks;
    private int at, id;
    private String wrong;

    private final TerrainChunk chunk;

    private Terrain(boolean live, World w, Scratch room, TerrainChunk chunk) {
        this.live = live; this.world = w; this.room = room; this.chunk = chunk;
        states = w.states; block = w.block; minY = w.minCellY * w.cellH; rows = w.cellsY * w.cellH; cellW = w.cellW; cellH = w.cellH; blocks = 256 * rows; hooked = asked;
    }

    // ------------------------------------------------------------------ the chunk written whole

    /** Writes a chunk's blocks in place of the game's loop (src/game/.../HyperFill). */
    public interface Fills {
        boolean whole(Terrain t, Object noise, Object chunk) throws Throwable;
        void check(Terrain t, Object noise, Object chunk) throws Throwable;
    }

    private static volatile Fills fills;
    private static volatile String loop;
    /** True until the block rule is found to be the game's own, with nothing of a mod in it. */
    private static volatile boolean asked = true;
    private static final Set<String> WRITES = Collections.newSetFromMap(new ConcurrentHashMap<String, Boolean>());
    private static final int NEEDED = 4;

    public static void rule(boolean hooked) { asked = hooked; }

    /** The patcher found the code of a class the whole writing stands in for to be the game's own (why empty), or not. */
    public static void writes(String cls, String why) {
        if (why.isEmpty()) WRITES.add(cls);
        else if (loop == null) { loop = why; Log.info("new chunks are written block by block: " + why); }
    }

    /** Run by the generator's class initialiser: defines the class that writes chunks beside it. */
    public static void define(MethodHandles.Lookup in) {
        String why = GameClasses.all(in, "HyperFill");
        if (why == null) try {
            fills = (Fills) Class.forName("net.minecraft.world.level.levelgen.HyperFill", true, in.lookupClass().getClassLoader()).getDeclaredConstructor().newInstance();
        } catch (Throwable t) { why = String.valueOf(t.getCause() != null ? t.getCause() : t); }
        if (why != null) writes("HyperFill", why);
    }

    /** Whether the chunk is filled and the loop has nothing left to do. */
    public static boolean whole(Terrain t, Object noise, Object chunk) {
        if (t == null) return false;
        try {
            Fills f = fills;
            if (f == null || loop != null || WRITES.size() < NEEDED) return t.live && t.leave(null);
            if (!f.whole(t, noise, chunk)) return false;
        } catch (Throwable e) { throw new IllegalStateException("writing a chunk whole", e); }
        t.chunk.mchyper$terrain(null);
        return true;
    }

    /** Called where the loop has ended. */
    public static void check(Terrain t, Object noise, Object chunk) {
        if (t == null || t.live || !t.untouched || SHADOW.disabled()) return;
        try { fills.check(t, noise, chunk); } catch (Throwable e) { SHADOW.mismatch("comparing a chunk written whole: " + e); }
    }

    /** The game's loop places the blocks. */
    public boolean leave(String why) {
        ids();
        if (why != null && SAID.size() < 32 && SAID.add(why)) Log.info("a chunk is written block by block: " + why);
        return false;
    }

    public void wrong(String why) { SHADOW.mismatch(why); }

    /** The blocks in the loop's order, to read and change; {@link #put} hands changes back to Blood. */
    public byte[] ids() {
        if (ids == null) {
            byte[] reuse = room.idsBuf;
            if (reuse == null || reuse.length != blocks) room.idsBuf = reuse = new byte[blocks];
            ids = reuse;
            ByteBuffer d = room.b.duplicate();
            d.position(room.ids);
            d.get(ids);
        }
        return ids;
    }

    public void put(byte[] ids) {
        ByteBuffer d = room.b.duplicate();
        d.position(room.ids);
        d.put(ids);
    }

    public byte at(int i) { return room.b.get(room.ids + i); }

    public void again() { at = 0; }

    /** The id of a state a mod put in place of the game's; -1 when there is no room for it. */
    public int id(Object state) {
        if (state == null || state == block) return 1;
        try { return state(world, state, Class.forName("net.minecraft.world.level.block.Blocks", false, state.getClass().getClassLoader())); } catch (Exception e) { return -1; }
    }

    /** `fill_sections` over the chunk's blocks: how many ask for a fluid update, or -1. */
    public int sections(ByteBuffer traits, ByteBuffer raw, int words, ByteBuffer kinds, int numbers, ByteBuffer tops, ByteBuffer marks, int most) {
        return (int) TerrainNative.done(TerrainNative.sections(room.g.at, 16, room.at0 + room.ids, blocks, Native.address(traits), 128, Native.address(raw), words, Native.address(kinds), numbers, Native.address(tops), 512, Native.address(marks), most)) - 1;
    }

    // ------------------------------------------------------------------ the chunk written by the game's loop

    /** The next block's state in the loop's order; null means the generator's default block, as from the game's own rule. */
    public Object next() { return states[(id = ids[at++]) & 127]; }

    /** Whether the block just handed out needs a fluid update. */
    public boolean update() { return id < 0; }

    /** Compares the game's own answer (chunks run both ways). */
    public static Object seen(Object state, Terrain t) {
        if (t != null) {
            Object ours = t.next();
            if (ours != state && t.wrong == null) t.wrong = "block " + (t.at - 1) + ": game " + state + ", Blood " + ours;
        }
        return state;
    }

    /** As {@link #seen}, for the fluid-update flag. The game reads it for every block that is not air; only blocks holding a fluid use it. */
    public static boolean seenUpdate(boolean flag, Terrain t) {
        if (t != null && flag != t.update() && t.wrong == null && t.fluid()) t.wrong = "fluid update at block " + (t.at - 1) + ": game " + flag;
        return flag;
    }

    private boolean fluid() { return (id & 127) >= 8 || (id & 127) == 0; }

    /** Called when the loop ends. */
    public static void end(Terrain t) {
        if (t == null) return;
        t.chunk.mchyper$terrain(null);
        if (t.at != t.ids.length) SHADOW.mismatch("the loop visited " + t.at + " of " + t.ids.length + " blocks");
        else if (t.wrong != null) SHADOW.mismatch(t.wrong);
        else if (!t.live) SHADOW.verified();
    }

    // ------------------------------------------------------------------ pinned game code

    private static final Map<String, String> PINS = new ConcurrentHashMap<String, String>();

    /** The patcher's verdict on one class whose code Blood repeats: "" when it is the code that was read, else what differs. */
    public static void pin(String cls, String verdict) { PINS.put(cls, verdict); }

    private static void need(String... classes) {
        for (String c : classes) {
            String v = PINS.get(c);
            if (v == null) throw new Unsupported(c + " was not checked when it loaded");
            if (!v.isEmpty()) throw new Unsupported(c + " is not the code Blood repeats: " + v);
        }
    }

    // ------------------------------------------------------------------ one world's tables

    private static final String P = "net.minecraft.world.level.levelgen.";

    static final class World {
        /** The first chunk's NoiseChunk, until Heights has read its size; and what answers height queries. */
        Object first;
        volatile Heights heights;
        TerrainGraph.Program program;
        Object[] interps;                   // the game function behind each interpolator
        int cellW, cellH, cellsY, cellsXZ, minCellY;
        boolean aquifer;
        Object[] states;
        Object block;
        byte[] flags = new byte[128];
        Mem global, flagMem, ore, seeds;
        Object picker;
        MethodHandle status, centreAt, nextInt, pack, column, known, put, surface;
        int[][] offsets;
        Field level, type;
        final Edge[] edges = new Edge[EDGES];
        final Spot[] spots = new Spot[SPOTS * 2];
        /** 0: nothing kept; heights below -32766 or above 32767 are not. */
        final long[] columns = new long[COLUMNS];
    }

    /** One slot of a world's aquifer grid, which the chunks around it all ask for: its centre and the game's own fluid level there. The level depends on who asks in one way: a chunk
     * reads erosion and depth from its flat cache, four blocks to a value, where that covers them, and at the very block outside it. */
    private static final class Spot {
        final int gx, gy, gz, x, y, z, level, id;
        final boolean flat;
        final Object status;

        Spot(int gx, int gy, int gz, boolean flat, int x, int y, int z, Object status, int level, int id) { this.flat = flat; this.gx = gx; this.gy = gy; this.gz = gz; this.x = x; this.y = y; this.z = z; this.status = status; this.level = level; this.id = id; }

        static int at(int gx, int gy, int gz) { return ((gx * 0x9E3779B1 ^ gz * 0x85EBCA77) >>> 7) + gy * 1031 & SPOTS - 1; }

        /** What is kept for a grid slot, for a chunk whose flat cache is n by n quarts from qx, qz; null when it is not known. */
        static Spot of(Spot[] all, int gx, int gy, int gz, int qx, int qz, int n) {
            int i = at(gx, gy, gz);
            for (int k = 0; k < 2; k++) {
                Spot t = all[i + k * SPOTS];
                if (t != null && t.gx == gx && t.gy == gy && t.gz == gz && t.flat == (k == 1) && t.flat == flat(t.x, t.z, qx, qz, n)) return t;
            }
            return null;
        }

        static boolean flat(int x, int z, int qx, int qz, int n) { int i = (x >> 2) - qx, j = (z >> 2) - qz; return i >= 0 && i < n && j >= 0 && j < n; }
    }

    /** The corners of a chunk's edge at one x and z, which the chunks beside it have too: every interpolator's values from the bottom up, and what `have` says of each. */
    private static final class Edge {
        final int x, z;
        final double[] values;
        final byte[] have;

        Edge(int x, int z, double[] values, byte[] have) { this.x = x; this.z = z; this.values = values; this.have = have; }

        static int at(int x, int z) { return ((x >> 2) * 0x9E3779B1 ^ (z >> 2) * 0x85EBCA77) >>> 13 & EDGES - 1; }
    }

    private static final int EDGES = 1 << 11, SPOTS = 1 << 15, COLUMNS = 1 << 16, COLUMN_BITS = 24;

    /** Where the surface height of a column (on the game's grid of 4) is kept, and the word it is kept as: the column and the height in one, so threads need no lock. */
    private static int columnAt(int x, int z) { return ((x >> 2) * 0x9E3779B1 ^ (z >> 2) * 0x85EBCA77) >>> 16 & COLUMNS - 1; }

    private static long column(int x, int z, int level) {
        long c = ((long) (x >> 2) & (1 << COLUMN_BITS) - 1) << 40 | ((long) (z >> 2) & (1 << COLUMN_BITS) - 1) << 16;
        return c | (level == Integer.MAX_VALUE ? 0x8001 : level & 0xffff);
    }

    static final Map<Object, Object> WORLDS = Collections.synchronizedMap(new WeakHashMap<Object, Object>());

    static final class Scratch {
        /** No fluid level is known yet. */
        boolean fresh;
        ByteBuffer b;
        /** The buffer's address, and its first one a cache line starts at; where in it the last chunk's blocks are. */
        long at0, at;
        int ids;
        byte[] idsBuf;
        Mem centre, status, q, g, columns, levels, keep, have;
        int slots;
        final LongSet asked = new LongSet();
    }

    private static final ThreadLocal<Scratch> SCRATCH = new ThreadLocal<Scratch>() { @Override protected Scratch initialValue() { return new Scratch(); } };

    /**
     * Runs Blood for the chunk of `noise` and says how the loop gets its blocks; null leaves the chunk to stock.
     * The world's tables are built, and every node of its graph checked against the game, on its first chunk.
     */
    public static Terrain begin(Object noise, Object generator, Object random, int minCellY, int cellCountY) {
        if (SHADOW.disabled()) return null;
        long n = CHUNKS.incrementAndGet();
        World w = null;
        try {
            w = world(noise, generator, random, minCellY, cellCountY);
            if (w == null) return null;
            boolean live = n > WARMUP && n % (Shadow.every < 64 ? Shadow.every : EVERY) != 0;     // shadow=all checks every chunk
            if (!fill(w, noise, n <= WARMUP, live)) return null;
            SHADOW.count();
            Terrain t = new Terrain(live, w, SCRATCH.get(), (TerrainChunk) noise);
            if (!live) t.ids();
            t.chunk.mchyper$terrain(t);
            return t;
        } catch (Unsupported e) {
            WORLDS.put(random, e.getMessage());
            Log.say("terrain stays stock for this world: " + e.getMessage());
        } catch (Throwable t) {
            WORLDS.put(random, String.valueOf(t));
            Log.say("terrain stays stock for this world: " + t);
        }
        SHADOW.fallback();
        return null;
    }

    private static final Set<String> SAID = Collections.synchronizedSet(new HashSet<String>());

    /** Leaves one chunk to the game; each reason is said once, every chunk is counted. */
    private static <T> T stay(String why) {
        SHADOW.fallback();
        if (SAID.size() < 32 && SAID.add(why)) Log.say("a terrain chunk stays stock: " + why);
        return null;
    }

    private static World world(Object noise, Object generator, Object random, int minCellY, int cellCountY) throws Throwable {
        Object known = WORLDS.get(random);
        if (known == null) synchronized (WORLDS) {
            known = WORLDS.get(random);
            if (known == null) WORLDS.put(random, known = build(noise, generator, random, minCellY, cellCountY));
        }
        if (known instanceof String) return stay("its world is stock, see above");
        World w = (World) known;
        // a chunk that blends into old terrain, or a view of other size, is not what the tables were built for
        Object blender = field(noise, "blender");
        if (blender != EMPTY.get(blender.getClass())) return stay("it blends into older terrain");
        if (integer(noise, "cellNoiseMinY") != w.minCellY || minCellY != w.minCellY || cellCountY != w.cellsY || integer(noise, "cellCountY") != w.cellsY || integer(noise, "cellCountXZ") != w.cellsXZ)
            return stay("it has another size than the world's first chunk");
        if (field(noise, "aquifer").getClass().getName().equals(P + "Aquifer$NoiseBasedAquifer") != w.aquifer) return stay("it has another aquifer than the world's first chunk");
        return w;
    }

    private static final ClassValue<Object> EMPTY = new ClassValue<Object>() {
        @Override protected Object computeValue(Class<?> c) {
            try {
                Class<?> b = c;
                while (!b.getName().endsWith(".Blender")) b = b.getSuperclass();
                Method m = b.getDeclaredMethod("empty");
                m.setAccessible(true);
                return m.invoke(null);
            } catch (Exception e) { throw new Unsupported("no empty blender: " + e); }
        }
    };

    static Object emptyBlender(Class<?> c) { return EMPTY.get(c); }

    private static World build(Object noise, Object generator, Object random, int minCellY, int cellCountY) throws Throwable {
        long t0 = System.nanoTime();
        need(P + "NoiseChunk", P + "NoiseChunk$NoiseInterpolator", P + "NoiseChunk$CacheAllInCell", P + "NoiseBasedChunkGenerator", P + "Aquifer$FluidStatus", P + "material.MaterialRuleList");
        World w = new World();
        w.cellW = integer(noise, "cellWidth"); w.cellH = integer(noise, "cellHeight");
        w.cellsY = cellCountY; w.cellsXZ = integer(noise, "cellCountXZ"); w.minCellY = minCellY;
        if (w.cellW * w.cellsXZ != 16 || integer(noise, "noiseSizeXZ") != 4) throw new Unsupported("cells of " + w.cellW + " x " + w.cellsXZ);
        ClassLoader l = noise.getClass().getClassLoader();
        Object settings = TerrainGraph.call(field(generator, "settings"), "value"), router = TerrainGraph.call(random, "router");
        boolean veins = (Boolean) TerrainGraph.call(settings, "oreVeinsEnabled");
        Object aq = field(noise, "aquifer");
        w.aquifer = aq.getClass().getName().equals(P + "Aquifer$NoiseBasedAquifer");
        if (w.aquifer) need(P + "Aquifer$NoiseBasedAquifer");
        else if (aq.getClass().getName().equals(P + "Aquifer$1")) need(P + "Aquifer$1");
        else throw new Unsupported("unknown aquifer " + aq.getClass().getName());
        if (veins) need(P + "OreVeinifier");

        TerrainGraph graph = new TerrainGraph();
        TerrainGraph.Node density = graph.read(TerrainGraph.call(router, "finalDensity"));
        TerrainGraph.Node[] extra = new TerrainGraph.Node[4];
        if (veins) {
            extra[0] = graph.read(TerrainGraph.call(router, "veinToggle"));
            extra[1] = graph.read(TerrainGraph.call(router, "veinRidged"));
            extra[2] = graph.read(TerrainGraph.call(router, "veinGap"));
        }
        if (w.aquifer) extra[3] = graph.read(TerrainGraph.call(router, "barrierNoise"));
        TerrainGraph.Node rough = w.aquifer ? graph.read(TerrainGraph.call(router, "initialDensityWithoutJaggedness")) : null;
        graph.prove();
        Object size = field(noise, "noiseSettings");
        int low = (Integer) TerrainGraph.call(size, "minY"), tall = (Integer) TerrainGraph.call(size, "height");
        int points = Math.max(Math.max((w.cellsXZ + 1) * (cellCountY + 1), w.cellW * w.cellW * w.cellH), 25);
        w.program = graph.compile(density, extra, (points + 7) / 4 * 4, rough, low + tall, w.cellH, tall / w.cellH + 1);
        w.interps = new Object[graph.interps.size()];
        for (int i = 0; i < w.interps.length; i++) w.interps[i] = graph.interps.get(i).in[0].stock;

        // Block ids: 0 air, 1 default (null), 2..7 vein blocks, then every fluid state met.
        w.states = new Object[128];
        Class<?> blocks = Class.forName("net.minecraft.world.level.block.Blocks", true, l);
        Object air = TerrainGraph.call(constant(blocks, "AIR"), "defaultBlockState");
        w.states[0] = air;
        w.block = TerrainGraph.call(settings, "defaultBlock");
        if (veins) {
            Class<?> vein = Class.forName(P + "OreVeinifier$VeinType", true, l);
            int[] ore = {w.program.top[1], w.program.top[2], w.program.top[3], w.program.result[1], w.program.result[2], 0, 0, 0, 0, 0, w.program.toggle};
            int kind = 0;
            for (String name : new String[]{"COPPER", "IRON"}) {
                Object v = constant(vein, name);
                w.states[2 + kind * 3] = field(v, "ore"); w.states[3 + kind * 3] = field(v, "rawOreBlock"); w.states[4 + kind * 3] = field(v, "filler");
                ore[6 + kind * 2] = integer(v, "minY"); ore[7 + kind * 2] = integer(v, "maxY");
                kind++;
            }
            w.ore = Mem.of(ore);
            w.seeds = Mem.of(seeds(field(random, "oreRandom")));
        } else { w.ore = new Mem(0, 4); w.seeds = new Mem(0, 8); }

        // The generator's fluid picker looks at y only (its code is pinned): one entry per y, from one below the bottom.
        w.picker = field(aq, w.aquifer ? "globalFluidPicker" : "val$fluidRule");
        if (!w.picker.getClass().getName().startsWith(P + "NoiseBasedChunkGenerator$$Lambda")) throw new Unsupported("unknown fluid picker " + w.picker.getClass().getName());
        Class<?> fluidStatus = Class.forName(P + "Aquifer$FluidStatus", false, l);
        w.level = open(fluidStatus, "fluidLevel"); w.type = open(fluidStatus, "fluidType");
        Method pick = TerrainGraph.method(w.picker.getClass(), "computeFluid", 3), atY = TerrainGraph.method(fluidStatus, "at", 1);
        Class<?> picker = Class.forName(P + "Aquifer$FluidPicker", false, l);
        pick = TerrainGraph.method(picker, "computeFluid", 3);
        int bottom = minCellY * w.cellH;
        byte[] global = new byte[cellCountY * w.cellH + 1];
        for (int i = 0; i < global.length; i++) {
            int y = bottom - 1 + i;
            global[i] = (byte) state(w, atY.invoke(pick.invoke(w.picker, 0, y, 0), y), blocks);
        }
        w.global = Mem.of(global);
        if (w.aquifer) {
            MethodHandles.Lookup look = MethodHandles.lookup();
            w.status = look.unreflect(TerrainGraph.method(aq.getClass(), "getAquiferStatus", 1)).asType(MethodType.methodType(Object.class, Object.class, long.class));
            Object factory = field(aq, "positionalRandomFactory");
            Class<?> rnd = Class.forName("net.minecraft.util.RandomSource", false, l);
            w.centreAt = look.unreflect(find(Class.forName(P + "PositionalRandomFactory", false, l), "at", int.class, int.class, int.class)).asType(MethodType.methodType(Object.class, Object.class, int.class, int.class, int.class));
            w.nextInt = look.unreflect(find(rnd, "nextInt", int.class)).asType(MethodType.methodType(int.class, Object.class, int.class));
            w.pack = look.unreflect(find(Class.forName("net.minecraft.core.BlockPos", false, l), "asLong", int.class, int.class, int.class));
            if (factory == null) throw new Unsupported("no aquifer random");
            Class<?> map = Class.forName("it.unimi.dsi.fastutil.longs.Long2IntMap", false, l);
            w.column = look.unreflect(find(Class.forName("net.minecraft.server.level.ColumnPos", false, l), "asLong", int.class, int.class));
            w.known = look.findVirtual(map, "containsKey", MethodType.methodType(boolean.class, long.class)).asType(MethodType.methodType(boolean.class, Object.class, long.class));
            w.put = look.findVirtual(map, "put", MethodType.methodType(int.class, long.class, int.class)).asType(MethodType.methodType(int.class, Object.class, long.class, int.class));
            w.surface = look.unreflect(TerrainGraph.method(noise.getClass(), "preliminarySurfaceLevel", 2)).asType(MethodType.methodType(int.class, Object.class, int.class, int.class));
            w.offsets = (int[][]) constant(aq.getClass(), "SURFACE_SAMPLING_OFFSETS_IN_CHUNKS");
        }
        w.flagMem = Mem.of(w.flags);
        w.first = noise;
        Log.say("terrain runs on Blood for this world: " + w.program.nodeCount + " density nodes checked against the game, " + w.program.instructions
            + " instructions, aquifer " + (w.aquifer ? "on" : "off") + ", ore veins " + (veins ? "on" : "off") + ", " + (System.nanoTime() - t0) / 1000000 + " ms");
        return w;
    }

    private static Method find(Class<?> c, String name, Class<?>... args) throws NoSuchMethodException {
        for (Class<?> k = c; k != null; k = k.getSuperclass()) try {
            Method m = k.getDeclaredMethod(name, args);
            m.setAccessible(true);
            return m;
        } catch (NoSuchMethodException e) { continue; }
        throw new NoSuchMethodException(c.getName() + "." + name);
    }

    private static Field open(Class<?> c, String name) throws NoSuchFieldException { Field f = c.getDeclaredField(name); f.setAccessible(true); return f; }

    private static Object constant(Class<?> c, String name) throws Exception { return open(c, name).get(null); }

    private static long[] seeds(Object factory) {
        if (!factory.getClass().getName().equals(P + "XoroshiroRandomSource$XoroshiroPositionalRandomFactory")) throw new Unsupported("ore random is " + factory.getClass().getName());
        return new long[]{(Long) TerrainGraph.get(factory, "seedLo"), (Long) TerrainGraph.get(factory, "seedHi")};
    }

    /** Id of a fluid's block state, adding it on first sight. */
    private static synchronized int state(World w, Object s, Class<?> blocks) throws Exception {
        if (s == w.states[0]) return 0;
        for (int i = 8; i < 128; i++) {
            if (w.states[i] == s) return i;
            if (w.states[i] == null) {
                Object block = TerrainGraph.call(s, "getBlock");
                int f = (block == constant(blocks, "LAVA") ? 1 : 0) | (block == constant(blocks, "WATER") ? 2 : 0)
                    | ((Boolean) TerrainGraph.call(TerrainGraph.call(s, "getFluidState"), "isEmpty") ? 0 : 4);
                w.flags[i] = (byte) f;
                if (w.flagMem != null) w.flagMem.b.put(i, (byte) f);
                w.states[i] = s;
                return i;
            }
        }
        throw new Unsupported("more than 120 fluid states");
    }

    // ------------------------------------------------------------------ one chunk

    private static final ClassValue<Map<String, Field>> FIELDS = new ClassValue<Map<String, Field>>() {
        @Override protected Map<String, Field> computeValue(Class<?> c) {
            Map<String, Field> m = new HashMap<String, Field>();
            for (Class<?> k = c; k != null && k != Object.class; k = k.getSuperclass())
                for (Field f : k.getDeclaredFields()) if (!m.containsKey(f.getName())) { try { f.setAccessible(true); } catch (RuntimeException e) { continue; } m.put(f.getName(), f); }
            return m;
        }
    };

    static Object field(Object o, String name) {
        Field f = FIELDS.get(o.getClass()).get(name);
        if (f == null) throw new Unsupported("cannot read " + o.getClass().getName() + "." + name);
        try { return f.get(o); } catch (IllegalAccessException e) { throw new Unsupported(name + ": " + e); }
    }

    private static int integer(Object o, String name) { return ((Number) field(o, name)).intValue(); }

    /** Every interpolator corner of one chunk against the game's compute(): what the node check cannot see, namely laziness and flat caches. */
    private static void corners(World w, ByteBuffer b, int at, int x0, int y0, int z0) throws Exception {
        int nxz = w.cellsXZ + 1, ny = w.cellsY + 1, i = 0;
        ClassLoader l = w.states[0].getClass().getClassLoader();
        Constructor<?> point = Class.forName(P + "DensityFunction$SinglePointContext", false, l).getDeclaredConstructor(int.class, int.class, int.class);
        point.setAccessible(true);
        Method compute = TerrainGraph.method(Class.forName(P + "DensityFunction", false, l), "compute", 1);
        for (Object f : w.interps) for (int x = 0; x < nxz; x++) for (int z = 0; z < nxz; z++) for (int y = 0; y < ny; y++, i++) {
            double want = (Double) compute.invoke(f, point.newInstance(x0 + x * w.cellW, y0 + y * w.cellH, z0 + z * w.cellW)), got = b.getDouble(at + i * 8);
            if (Double.doubleToRawLongBits(want) != Double.doubleToRawLongBits(got))
                throw new Unsupported("cell corner " + (x0 + x * w.cellW) + " " + (y0 + y * w.cellH) + " " + (z0 + z * w.cellW) + " of interpolator " + i / (nxz * nxz * ny) + ": game " + want + ", Blood " + got);
        }
    }

    /** Columns not seen before in this chunk. */
    private static final class LongSet {
        long[] a = new long[4096];
        boolean[] used = new boolean[4096];
        int n;

        void clear() { Arrays.fill(used, false); n = 0; }

        boolean add(long v) {
            if (n * 2 >= a.length) {
                long[] old = a;
                boolean[] had = used;
                a = new long[old.length * 2]; used = new boolean[old.length * 2]; n = 0;
                for (int i = 0; i < old.length; i++) if (had[i]) add(old[i]);
            }
            int i = (int) ((v * 0x9E3779B97F4A7C15L) >>> 40) & a.length - 1;
            for (; used[i]; i = i + 1 & a.length - 1) if (a[i] == v) return false;
            used[i] = true; a[i] = v; n++;
            return true;
        }
    }

    /**
     * Puts the surface heights the game's fluid code is about to ask for into the game's own cache, a batch at a time: each centre's own
     * column, then the columns around the centres that are not far above it. In a chunk run both ways the game computes them and they are compared.
     */
    private static void surfaces(World w, Object noise, Scratch s, int[] wanted, int count, long m, long wi, boolean live) throws Throwable {
        TerrainGraph.Program p = w.program;
        int max = TerrainGraph.COLUMNS, n = 0;
        if (s.columns == null) { s.columns = new Mem(max * 2, 4); s.levels = new Mem(max, 4); }
        if (s.keep == null || s.keep.n < p.surfaceValues) s.keep = new Mem(p.surfaceValues, 8);
        Object cache = field(noise, "preliminarySurfaceLevel");
        s.asked.clear();
        for (int pass = 0; pass < 2; pass++) {
            for (int i = 0; i < count; i++) {
                int at = wanted[i] * 12, x = s.centre.b.getInt(at), y = s.centre.b.getInt(at + 4), z = s.centre.b.getInt(at + 8);
                if (pass == 1 && y - 12 > (int) w.surface.invokeExact(noise, x, z) + 8) continue;     // the game stops at the centre's own column
                for (int[] o : w.offsets) {
                    if ((o[0] == 0 && o[1] == 0) != (pass == 0)) continue;
                    int cx = x + o[0] * 16 & -4, cz = z + o[1] * 16 & -4;
                    long key = (long) w.column.invokeExact(cx, cz);
                    if (!s.asked.add(key) || (boolean) w.known.invokeExact(cache, key)) continue;
                    if (live) {
                        long kept = w.columns[columnAt(cx, cz)];
                        if ((kept & 0xffff) != 0 && (kept ^ column(cx, cz, 0)) >>> 16 == 0) {
                            short level = (short) kept;
                            int old = (int) w.put.invokeExact(cache, key, level == -0x7fff ? Integer.MAX_VALUE : level - 1);
                            continue;
                        }
                    }
                    s.columns.b.putInt(n * 8, cx); s.columns.b.putInt(n * 8 + 4, cz);
                    if (++n == max) { batch(w, noise, cache, s, n, m, wi, live); n = 0; }
                }
            }
            if (n > 0) { batch(w, noise, cache, s, n, m, wi, live); n = 0; }
        }
    }

    private static void batch(World w, Object noise, Object cache, Scratch s, int n, long m, long wi, boolean live) throws Throwable {
        TerrainGraph.Program p = w.program;
        TerrainNative.done(TerrainNative.surface(s.g.at, 16, p.code.at, p.code.n, p.k.at, p.k.n, p.regions.at, p.regions.n, p.noise.at, p.noise.n, p.tab.at, p.tab.n, p.perm.at, p.perm.n,
            p.sp.at, p.sp.n, p.sf.at, p.sf.n, p.surface.at, p.surface.n, p.surfaceOuts.at, p.surfaceOuts.n, s.columns.at, n * 2L, s.keep.at, p.surfaceValues, m, p.doubles, wi, p.ints, s.levels.at, n));
        for (int i = 0; i < n; i++) {
            int x = s.columns.b.getInt(i * 8), z = s.columns.b.getInt(i * 8 + 4), level = s.levels.b.getInt(i * 4);
            // one more than the height, so that no height is 0
            if (level == Integer.MAX_VALUE || level > -32766 && level < 32767) w.columns[columnAt(x, z)] = column(x, z, level == Integer.MAX_VALUE ? level : level + 1);
            if (live) { int old = (int) w.put.invokeExact(cache, (long) w.column.invokeExact(x, z), level); continue; }
            int game = (int) w.surface.invokeExact(noise, x, z);
            if (game != level) throw new Unsupported("surface height at " + x + " " + z + ": game " + game + ", Blood " + level);
        }
    }

    private static final int UNKNOWN = Integer.MIN_VALUE, WANTED = UNKNOWN + 1;

    /**
     * Fills in the fluid levels that blocks of the given densities ask for and are not known yet; returns how many the aquifer has.
     * The game's own method decides each level. `s.g` says where the blocks are; `below` is the y under the world.
     */
    static int levels(World w, Object noise, Object aq, Scratch s, int below, long de, int blocks, long ki, int cells, long m, long wi, boolean live) throws Throwable {
        int gx = integer(aq, "minGridX"), gy = integer(aq, "minGridY"), gz = integer(aq, "minGridZ"), sx = integer(aq, "gridSizeX"), sz = integer(aq, "gridSizeZ");
        int slots = ((long[]) field(aq, "aquiferLocationCache")).length;
        if (s.slots < slots) { s.centre = new Mem(slots * 3, 4); s.status = new Mem(slots * 2, 4); s.slots = slots; }
        if (s.q == null) s.q = new Mem(6, 4);
        int[] q = {gx, gy, gz, sx, sz, below};
        for (int i = 0; i < 6; i++) s.q.b.putInt(i * 4, q[i]);
        if (s.fresh) for (int i = 0; i < slots; i++) { s.status.b.putInt(i * 8, UNKNOWN); s.status.b.putInt(i * 8 + 4, 0); }
        s.fresh = false;
        int want = (int) TerrainNative.done(TerrainNative.wants(s.g.at, 16, s.q.at, 6, w.global.at, w.global.n, w.flagMem.at, w.flagMem.n, de, blocks, ki, cells, s.status.at, slots * 2L));
        if (want == 0) return slots;
        int[] wanted = new int[want];
        int k = 0;
        Object factory = field(aq, "positionalRandomFactory");
        Class<?> blockClass = Class.forName("net.minecraft.world.level.block.Blocks", false, w.states[0].getClass().getClassLoader());
        Object[] own = (Object[]) field(aq, "aquiferCache");
        int qx = integer(noise, "firstNoiseX"), qz = integer(noise, "firstNoiseZ"), side = integer(noise, "noiseSizeXZ") + 1;
        for (int i = 0; i < slots; i++) if (s.status.b.getInt(i * 8) == WANTED) {
            int cx = gx + i % sx, cz = gz + i / sx % sz, cy = gy + i / (sx * sz);
            Spot t = live ? Spot.of(w.spots, cx, cy, cz, qx, qz, side) : null;
            if (t != null) {
                s.centre.b.putInt(i * 12, t.x); s.centre.b.putInt(i * 12 + 4, t.y); s.centre.b.putInt(i * 12 + 8, t.z);
                s.status.b.putInt(i * 8, t.level); s.status.b.putInt(i * 8 + 4, t.id);
                if (own[i] == null) own[i] = t.status;      // the carvers ask the aquifer again
                continue;
            }
            wanted[k++] = i;
            // the centre stock draws for this grid cell, in stock's order
            Object r = (Object) w.centreAt.invokeExact(factory, cx, cy, cz);
            int x = cx * 16 + (int) w.nextInt.invokeExact(r, 10), y = cy * 12 + (int) w.nextInt.invokeExact(r, 9), z = cz * 16 + (int) w.nextInt.invokeExact(r, 10);
            s.centre.b.putInt(i * 12, x); s.centre.b.putInt(i * 12 + 4, y); s.centre.b.putInt(i * 12 + 8, z);
        }
        if (w.program.surface != null && k > 0) surfaces(w, noise, s, wanted, k, m, wi, live);
        for (int n = 0; n < k; n++) {
            int i = wanted[n], x = s.centre.b.getInt(i * 12), y = s.centre.b.getInt(i * 12 + 4), z = s.centre.b.getInt(i * 12 + 8);
            // the game's own method decides the level, and keeps it for the carvers
            Object st = (Object) w.status.invokeExact(aq, (long) w.pack.invokeExact(x, y, z));
            int level = w.level.getInt(st), id = state(w, w.type.get(st), blockClass), cx = gx + i % sx, cz = gz + i / sx % sz, cy = gy + i / (sx * sz);
            s.status.b.putInt(i * 8, level);
            s.status.b.putInt(i * 8 + 4, id);
            boolean flat = Spot.flat(x, z, qx, qz, side);
            Spot had = live ? null : Spot.of(w.spots, cx, cy, cz, qx, qz, side);
            if (had != null && (had.x != x || had.y != y || had.z != z || had.level != level || had.id != id))
                throw new Unsupported("fluid level around " + x + " " + y + " " + z + ": game " + level + ", kept " + had.level);
            w.spots[Spot.at(cx, cy, cz) + (flat ? SPOTS : 0)] = new Spot(cx, cy, cz, flat, x, y, z, st, level, id);
        }
        return slots;
    }

    /** A structure's height query (bridge/Heights): the answer, or null for the game's own code, whose answer then goes through {@link #seenHeight}. */
    @SuppressWarnings("unchecked") public static OptionalInt height(Object generator, Object accessor, Object random, int x, int z, Object want) {
        return Heights.ask(generator, accessor, random, x, z, (java.util.function.Predicate<Object>) want);
    }

    public static OptionalInt seenHeight(OptionalInt game, int x, int z) { return Heights.seen(game, x, z); }

    public static void refuseHeights(String why) { Heights.refuse(why); }

    /** Tells Blood which corners of the chunk's edge are known from the chunks beside it. */
    private static void known(World w, Scratch s, long co, int points, int x0, int z0, boolean none) {
        if (s.have == null || s.have.n < points) s.have = new Mem(points, 1);
        for (int i = 0; i < points; i++) s.have.b.put(i, (byte) 0);
        if (none) return;
        int nxz = w.cellsXZ + 1, ny = w.cellsY + 1, slots = w.program.cornerCount;
        DoubleBuffer to = null;
        for (int x = 0; x < nxz; x++) for (int z = 0; z < nxz; z++) {
            if (x > 0 && x < nxz - 1 && z > 0 && z < nxz - 1) continue;
            int bx = x0 + x * w.cellW, bz = z0 + z * w.cellW, at = (x * nxz + z) * ny;
            Edge e = w.edges[Edge.at(bx, bz)];
            if (e == null || e.x != bx || e.z != bz) continue;
            if (to == null) to = doubles(s, co);
            for (int i = 0; i < slots; i++) { to.position(i * points + at); to.put(e.values, i * ny, ny); }
            for (int y = 0; y < ny; y++) s.have.b.put(at + y, e.have[y]);
        }
    }

    /** Keeps the corners of the chunk's edge for the chunks beside it. */
    private static void keep(World w, Scratch s, long co, int points, int x0, int z0) {
        int nxz = w.cellsXZ + 1, ny = w.cellsY + 1, slots = w.program.cornerCount;
        DoubleBuffer from = doubles(s, co);
        for (int x = 0; x < nxz; x++) for (int z = 0; z < nxz; z++) {
            if (x > 0 && x < nxz - 1 && z > 0 && z < nxz - 1) continue;
            int bx = x0 + x * w.cellW, bz = z0 + z * w.cellW, at = (x * nxz + z) * ny, i = Edge.at(bx, bz);
            Edge e = w.edges[i];
            if (e != null && e.x == bx && e.z == bz) continue;
            // filled before the Edge is made: its final fields then show other threads whole arrays
            double[] values = new double[slots * ny];
            byte[] have = new byte[ny];
            for (int k = 0; k < slots; k++) { from.position(k * points + at); from.get(values, k * ny, ny); }
            for (int y = 0; y < ny; y++) have[y] = s.have.b.get(at + y);
            w.edges[i] = new Edge(bx, bz, values, have);
        }
    }

    private static DoubleBuffer doubles(Scratch s, long at) {
        ByteBuffer d = s.b.duplicate().order(java.nio.ByteOrder.nativeOrder());
        d.position((int) (at - s.at0));
        return d.asDoubleBuffer();
    }

    private static boolean fill(World w, Object noise, boolean check, boolean live) throws Throwable {
        TerrainGraph.Program p = w.program;
        int blocks = 256 * w.cellsY * w.cellH, side = 5, nxz = w.cellsXZ + 1, ny = w.cellsY + 1;
        int flats = Math.max(1, p.flatCount * side * side), points = nxz * nxz * ny, corners = Math.max(1, p.cornerCount * points);
        Scratch s = SCRATCH.get();
        // doubles: flats, corners, registers, beard, density; then ints; then ids
        long doubles = (long) flats + corners + p.doubles + 2L * blocks, bytes = doubles * 8 + p.ints * 4L + blocks + w.cellsXZ * w.cellsXZ * w.cellsY;
        if (s.b == null || s.b.capacity() < bytes + 64) {
            s.b = ByteBuffer.allocateDirect((int) (bytes + 64)).order(java.nio.ByteOrder.nativeOrder());
            s.at0 = Native.address(s.b);
            s.at = (s.at0 + 63) & -64L;
            s.g = new Mem(16, 4);
        }
        long fl = s.at, co = fl + flats * 8L, m = co + corners * 8L, be = m + p.doubles * 8L, de = be + blocks * 8L, wi = de + blocks * 8L, id = wi + p.ints * 4L, ki = id + blocks;
        int cells = w.cellsXZ * w.cellsXZ * w.cellsY;
        int x0 = integer(noise, "firstCellX") * w.cellW, z0 = integer(noise, "firstCellZ") * w.cellW, y0 = w.minCellY * w.cellH;
        int[] g = {p.cap, integer(noise, "firstNoiseX"), integer(noise, "firstNoiseZ"), side, w.cellW, w.cellH, nxz, ny, w.cellsXZ, w.cellsXZ, w.cellsY, x0, y0, z0, p.blockCoords ? 1 : 0, check ? 1 : 0};
        for (int i = 0; i < 16; i++) s.g.b.putInt(i * 4, g[i]);
        Object structures = field(noise, "beardifier");
        String shaped = shapedByMod(structures, x0, y0, z0, w.cellsY * w.cellH);
        if (shaped != null) { stay("a mod shapes its structures through " + shaped); return false; }
        boolean beard = beard(w, structures, s.b, (int) (be - s.at0), x0, y0, z0);
        known(w, s, co, points, x0, z0, check);
        if (TerrainNative.done(TerrainNative.density(s.g.at, 16, p.code.at, p.code.n, p.k.at, p.k.n, p.regions.at, p.regions.n, p.noise.at, p.noise.n, p.tab.at, p.tab.n, p.perm.at, p.perm.n,
            p.sp.at, p.sp.n, p.sf.at, p.sf.n, p.outs.at, p.outs.n, be, beard ? blocks : 0, p.sign.at, 6, p.sure.at, 2, fl, flats, co, corners, s.have.at, points, m, p.doubles, wi, p.ints, de, blocks, ki, cells)) != 0) throw new Unsupported("a corner is denser than its bound");
        keep(w, s, co, points, x0, z0);
        if (check) corners(w, s.b, (int) (co - s.at0), x0, y0, z0);
        if (s.q == null) s.q = new Mem(6, 4);
        s.fresh = true;
        int slots = w.aquifer ? levels(w, noise, field(noise, "aquifer"), s, y0 - 1, de, blocks, ki, cells, m, wi, live) : 0;
        TerrainNative.done(TerrainNative.blocks(s.g.at, 16, p.code.at, p.code.n, p.k.at, p.k.n, p.regions.at, p.regions.n, p.noise.at, p.noise.n, p.tab.at, p.tab.n, p.perm.at, p.perm.n,
            p.sp.at, p.sp.n, p.sf.at, p.sf.n, p.outs.at, p.outs.n, fl, flats, co, corners, s.have.at, points, m, p.doubles, wi, p.ints, de, blocks, ki, cells, p.result[0], s.q.at, w.aquifer ? 6 : 0, y0 - 1,
            s.centre == null ? s.q.at : s.centre.at, slots * 3L, s.status == null ? s.q.at : s.status.at, slots * 2L, w.global.at, w.global.n, w.flagMem.at, w.flagMem.n,
            w.ore.at, w.ore.n, w.seeds.at, w.seeds.n, w.aquifer ? p.top[4] : 0, id, blocks));
        s.ids = (int) (id - s.at0);
        return true;
    }

    /** Whether a mod put its own structures into the game's structure density. Its code may expect the game's order of blocks, so such a chunk stays stock. */
    private static String shapedByMod(Object beard, int x0, int y0, int z0, int height) throws Exception {
        String number = null;
        Object[] fluids = new Object[1];
        boolean pieces = ((Iterator<?>) field(beard, "pieceIterator")).hasNext() || ((Iterator<?>) field(beard, "junctionIterator")).hasNext();
        for (Map.Entry<String, Field> e : FIELDS.get(beard.getClass()).entrySet()) {
            if (e.getKey().equals("pieceIterator") || e.getKey().equals("junctionIterator") || Modifier.isStatic(e.getValue().getModifiers())) continue;
            Object v = e.getValue().get(beard);
            if (v == null || v instanceof Collection && ((Collection<?>) v).isEmpty() || v instanceof Iterator && !((Iterator<?>) v).hasNext() || v.getClass().getName().equals(P + "NoiseChunk")) continue;
            if (v instanceof Collection && terms(v, fluids) != null) { pieces = true; continue; }
            // a number says where or how much; without pieces next to it there should be nothing to shape, which is asked below
            if (v instanceof Number || v instanceof Boolean) { number = e.getKey(); continue; }
            return e.getKey() + " (" + v.getClass().getName() + ")";
        }
        if (number == null || pieces) return null;
        Constructor<?> point = Class.forName(P + "DensityFunction$SinglePointContext", false, beard.getClass().getClassLoader()).getDeclaredConstructor(int.class, int.class, int.class);
        point.setAccessible(true);
        Method compute = TerrainGraph.method(beard.getClass(), "compute", 1);
        for (int i = 0; i < 64; i++) if ((Double) compute.invoke(beard, point.newInstance(x0 + i * 7 % 16, y0 + i * height / 64, z0 + i * 11 % 16)) != 0.0) return number;
        return null;
    }

    /** Structures near the chunk press on the density. Their formula stays the game's: one call per block, only in chunks that have any. */
    private static boolean beard(World w, Object beard, ByteBuffer b, int at, int x0, int y0, int z0) throws Throwable {
        String c = beard.getClass().getName();
        if (c.equals(P + "DensityFunctions$BeardifierMarker")) return false;
        if (!c.equals(P + "Beardifier")) throw new Unsupported("unknown structure density " + c);
        List<Added> added = null;
        for (Field f : FIELDS.get(beard.getClass()).values()) {
            Object v = Modifier.isStatic(f.getModifiers()) ? null : f.get(beard);
            if (!(v instanceof Collection) || ((Collection<?>) v).isEmpty()) continue;
            if (added == null) added = new ArrayList<Added>();
            List<Object[]> t = terms(v, new Object[1]);
            if (t != null) added.add(new Added(f, (Collection<?>) v, t));
        }
        if (added == null && !((Iterator<?>) field(beard, "pieceIterator")).hasNext() && !((Iterator<?>) field(beard, "junctionIterator")).hasNext()) return false;
        if (beard instanceof Beard && w.cellW <= 8) return near(w, beard, (Beard) beard, added, b, at, x0, y0, z0);
        ClassLoader l = beard.getClass().getClassLoader();
        Constructor<?> k = Class.forName(P + "DensityFunction$SinglePointContext", false, l).getDeclaredConstructor(int.class, int.class, int.class);
        k.setAccessible(true);
        MethodHandle point = MethodHandles.lookup().unreflectConstructor(k).asType(MethodType.methodType(Object.class, int.class, int.class, int.class));
        MethodHandle compute = MethodHandles.lookup().unreflect(TerrainGraph.method(beard.getClass(), "compute", 1)).asType(MethodType.methodType(double.class, Object.class, Object.class));
        for (int cx = 0; cx < w.cellsXZ; cx++) for (int cz = 0; cz < w.cellsXZ; cz++) for (int cy = w.cellsY - 1; cy >= 0; cy--)
            for (int y = w.cellH - 1; y >= 0; y--) for (int x = 0; x < w.cellW; x++) for (int z = 0; z < w.cellW; z++, at += 8)
                b.putDouble(at, (double) compute.invokeExact(beard, (Object) point.invokeExact(x0 + cx * w.cellW + x, y0 + cy * w.cellH + y, z0 + cz * w.cellW + z)));
        return true;
    }

    /** Classes of mods whose code is the one that was read (structure-terms.txt, patch/BeardPatch). */
    private static final Map<String, Boolean> READ = new ConcurrentHashMap<String, Boolean>();
    /** What a mod's structures are made of -> the classes that say how much such a piece presses on a block. */
    private static final Map<String, String[]> TERMS = new ConcurrentHashMap<String, String[]>();

    public static void term(String piece, String[] code) { TERMS.put(piece, code); }

    public static void read(String code, boolean asRead) { READ.put(code, asRead); }

    /**
     * The pieces a mod adds to the structure density, each with what it presses with, or null where that is not known. Known pieces press on nothing
     * past their padding and their kernel. While they work out a block they also mark it for the fluids, with one mark of a kind kept per chunk: the
     * whole chunk is asked before the first fluid, so all must keep the same kind, {@code kept}.
     */
    private static List<Object[]> terms(Object list, Object[] kept) throws Exception {
        List<Object[]> out = new ArrayList<Object[]>();
        for (Object piece : (Collection<?>) list) {
            String[] code = piece == null ? null : TERMS.get(piece.getClass().getName());
            if (code == null) return null;
            for (String c : code) if (READ.get(c) != Boolean.TRUE) return null;
            Object by = field(piece, "pieceTerrainAdaptation");
            if (READ.get(TerrainGraph.method(by.getClass(), "computeDensityFactor", 4).getDeclaringClass().getName()) != Boolean.TRUE) return null;
            Object fluid = field(by, "aquiferOverride");
            if (fluid != field(fluid, "NONE")) { if (kept[0] != null && kept[0] != fluid) return null; kept[0] = fluid; }
            out.add(new Object[]{piece, by});
        }
        return out;
    }

    /** How far a piece's or a junction's formula reaches: beyond it the game's answer is exactly 0 (patch/BeardPatch pins the code that says so). */
    private static final int REACH = 12;

    /** The same for a formula known to be the game's: only blocks within reach of a piece or a junction are asked, in the same order. */
    private static boolean near(World w, Object beard, Beard ask, List<Added> added, ByteBuffer b, int at, int x0, int y0, int z0) throws Exception {
        int high = w.cellsY * w.cellH, area = w.cellW * w.cellW;
        // a row is the blocks of one height in a column of cells; a bit is a block of it, along z first
        long[] in = new long[w.cellsXZ * w.cellsXZ * high];
        boolean any = false;
        for (String list : new String[]{"pieceIterator", "junctionIterator"}) {
            ListIterator<?> it = (ListIterator<?>) field(beard, list);
            int n = 0;
            for (; it.hasNext(); n++) {
                Object o = it.next();
                if (list.equals("pieceIterator")) {
                    Object box = field(o, "box");
                    int low = integer(box, "minY"), ground = low + integer(o, "groundLevelDelta");
                    any |= mark(w, in, integer(box, "minX") - REACH - x0, Math.min(low, ground) - REACH - y0, integer(box, "minZ") - REACH - z0,
                        integer(box, "maxX") + REACH - x0, Math.max(integer(box, "maxY"), ground) + REACH - y0, integer(box, "maxZ") + REACH - z0);
                } else any |= around(w, in, o, REACH, 0, x0, y0, z0);
            }
            while (n-- > 0) it.previous();      // the game's own calls start at the front
        }
        if (added != null) for (Added a : added) any |= a.mark(w, in, x0, y0, z0);
        if (!any) return false;
        int row = 0;
        try {
            for (int column = 0; column < w.cellsXZ * w.cellsXZ; column++) for (int cell = 0; cell < w.cellsY; cell++) {
                boolean asked = false;
                for (int r = 0; r < w.cellH; r++) asked |= in[row + r] != 0;
                int x = column / w.cellsXZ * w.cellW, y = high - 1 - cell * w.cellH, z = column % w.cellsXZ * w.cellW;
                if (asked && added != null) for (Added a : added) a.only(beard, x, y - w.cellH + 1, z, x + w.cellW - 1, y, z + w.cellW - 1);
                for (int r = 0; r < w.cellH; r++, y--) {
                    long bits = in[row++];
                    for (int i = 0; i < area; i++, at += 8) b.putDouble(at, (bits >>> i & 1) == 0 ? 0.0 : ask.mchyper$at(x0 + x + i / w.cellW, y0 + y, z0 + z + i % w.cellW));
                }
            }
        } finally {
            if (added != null) for (Added a : added) a.field.set(beard, a.all);
        }
        return true;
    }

    /** A list of pieces a mod adds. For the blocks of a cell its own code is given only those that reach into it: the others would add exactly 0. */
    private static final class Added {
        final Field field;
        final Collection<?> all;
        final List<Object[]> terms;
        final int[][] boxes;
        final Constructor<?> list;
        BitSet given;

        Added(Field field, Collection<?> all, List<Object[]> terms) throws Exception {
            this.field = field; this.all = all; this.terms = terms;
            boxes = new int[terms.size()][];
            list = all.getClass().getName().equals("it.unimi.dsi.fastutil.objects.ObjectArrayList") && !Modifier.isFinal(field.getModifiers()) ? all.getClass().getConstructor(Collection.class) : null;
        }

        boolean mark(World w, long[] in, int x0, int y0, int z0) {
            boolean any = false;
            for (int i = 0; i < boxes.length; i++) {
                Object piece = terms.get(i)[0], by = terms.get(i)[1];
                // the kernel holds distances from -(size / 2) up to what is left; a distance from a box is never below 0
                int size = integer(by, "kernelSize"), low = size / 2, far = size - low - 1, up = (int) ((Number) Terrain.field(by, "bottomOffset")).doubleValue();
                int[] m;
                if (FIELDS.get(piece.getClass()).containsKey("jigsawJunction")) {
                    Object j = Terrain.field(piece, "jigsawJunction");
                    int x = integer(j, "sourceX"), y = integer(j, "sourceGroundY") + up, z = integer(j, "sourceZ");
                    m = new int[]{x - low, y - low, z - low, x + far, y + far, z + far};
                } else {
                    Object box = Terrain.field(piece, "pieceBoundingBox"), wide = Terrain.field(by, "padding");
                    // which way the padding lies depends on how the piece is turned: the larger covers both
                    int side = far + Math.max(0, Math.max(integer(wide, "x"), integer(wide, "z")));
                    m = new int[]{integer(box, "minX") - side, integer(box, "minY") + up - Math.max(0, integer(wide, "bottom")) - far, integer(box, "minZ") - side,
                        integer(box, "maxX") + side, integer(box, "maxY") + up + Math.max(0, integer(wide, "top")) + far, integer(box, "maxZ") + side};
                }
                for (int k = 0; k < 6; k++) m[k] -= k % 3 == 0 ? x0 : k % 3 == 1 ? y0 : z0;
                boxes[i] = m;
                any |= Terrain.mark(w, in, m[0], m[1], m[2], m[3], m[4], m[5]);
            }
            return any;
        }

        void only(Object beard, int ax, int ay, int az, int bx, int by, int bz) throws Exception {
            if (list == null) return;
            BitSet want = new BitSet(boxes.length);
            for (int i = 0; i < boxes.length; i++) {
                int[] m = boxes[i];
                if (m[0] <= bx && m[3] >= ax && m[1] <= by && m[4] >= ay && m[2] <= bz && m[5] >= az) want.set(i);
            }
            if (want.equals(given)) return;
            given = want;
            List<Object> some = new ArrayList<Object>();
            for (int i = want.nextSetBit(0); i >= 0; i = want.nextSetBit(i + 1)) some.add(terms.get(i)[0]);
            field.set(beard, list.newInstance(some));
        }
    }

    private static boolean around(World w, long[] in, Object junction, int r, int up, int x0, int y0, int z0) {
        int x = integer(junction, "sourceX") - x0, y = integer(junction, "sourceGroundY") + up - y0, z = integer(junction, "sourceZ") - z0;
        return mark(w, in, x - r, y - r, z - r, x + r, y + r, z + r);
    }

    /** Marks a box of blocks, both ends in it, counted from the chunk's lowest corner. */
    private static boolean mark(World w, long[] in, int ax, int ay, int az, int bx, int by, int bz) {
        int high = w.cellsY * w.cellH, size = w.cellW;
        ax = Math.max(ax, 0); ay = Math.max(ay, 0); az = Math.max(az, 0); bx = Math.min(bx, 15); by = Math.min(by, high - 1); bz = Math.min(bz, 15);
        if (ax > bx || ay > by || az > bz) return false;
        for (int cx = ax / size; cx <= bx / size; cx++) for (int cz = az / size; cz <= bz / size; cz++) {
            long bits = 0;
            for (int x = Math.max(ax - cx * size, 0); x <= Math.min(bx - cx * size, size - 1); x++)
                for (int z = Math.max(az - cz * size, 0); z <= Math.min(bz - cz * size, size - 1); z++) bits |= 1L << x * size + z;
            int from = (cx * w.cellsXZ + cz) * high + high - 1;
            for (int y = ay; y <= by; y++) in[from - y] |= bits;
        }
        return true;
    }
}
