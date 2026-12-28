// Lighting: the increase half of LightEngine.runLightUpdates in Blood (blood-dropin/lighting.blood). This copies the sections
// the kernel asks for out of the game, and writes the changed light back the way setStoredLevel does.
package mchyper.bridge;

import java.lang.invoke.*;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.IntBuffer;
import java.nio.LongBuffer;
import java.util.*;
import java.util.concurrent.ConcurrentHashMap;
import mchyper.agent.Log;

public final class Light {
    private Light() {}

    /** Queues shorter than this stay stock: loading a section costs more than propagating a few entries. */
    static final int MIN_ENTRIES = 64;
    static final int MAX_SECTIONS = 4096, QUEUE = 1 << 20, SHAPES = 128, CLASSES = 256, BY_POSITION = 255;
    private static final Shadow SHADOW = Shadow.of("lighting.increase");
    /** Classes whose light code the patch proved unchanged, by binary name. */
    private static final Set<String> PROVED = Collections.newSetFromMap(new ConcurrentHashMap<String, Boolean>());
    private static volatile String refused;
    private static final Set<String> SAID = Collections.newSetFromMap(new ConcurrentHashMap<String, Boolean>());

    public static void proved(String name) { PROVED.add(name); }

    /** A class differs from what the kernel was ported from: every call stays stock. */
    public static void refuse(String why) {
        if (refused == null) refused = why;
    }

    private static int stock(String why) {
        if (SAID.add(why)) Log.say("lighting.increase left to stock: " + why);
        SHADOW.fallback();
        return 0;
    }

    private static final class Unsupported extends RuntimeException {
        Unsupported(String why) { super(why, null, false, false); }
    }

    // ---- the game's members, by the names the proved bytecode uses ----

    private static final Map<String, Field> FIELDS = new ConcurrentHashMap<String, Field>();
    private static final Map<String, Method> METHODS = new ConcurrentHashMap<String, Method>();

    private static void open(Class<?> c) throws Exception {
        try {
            Class.forName("mchyper.agent.Opens").getMethod("open", Class.class, Class.class).invoke(null, c, Light.class);
        } catch (ClassNotFoundException java8) {
            // no modules to open
        }
    }

    private static Field field(Class<?> c, String name) throws Exception {
        String key = c.getName() + '#' + name;
        Field f = FIELDS.get(key);
        if (f == null || f.getDeclaringClass().getClassLoader() != c.getClassLoader()) {
            for (Class<?> k = c; ; k = k.getSuperclass()) {
                if (k == null) throw new NoSuchFieldException(key);
                try { f = k.getDeclaredField(name); } catch (NoSuchFieldException e) { continue; }
                open(k);
                f.setAccessible(true);
                FIELDS.put(key, f);
                break;
            }
        }
        return f;
    }

    private static Method method(Class<?> c, String name, int params) throws Exception {
        String key = c.getName() + '#' + name + '/' + params;
        Method m = METHODS.get(key);
        if (m == null || !m.getDeclaringClass().isAssignableFrom(c)) {
            for (Class<?> k = c; m == null || !m.getName().equals(name); k = k.getSuperclass()) {
                if (k == null) {
                    for (Method i : c.getMethods()) if (i.getName().equals(name) && i.getParameterTypes().length == params) m = i;
                    if (m == null) throw new NoSuchMethodException(key);
                    break;
                }
                for (Method d : k.getDeclaredMethods()) if (d.getName().equals(name) && d.getParameterTypes().length == params && !d.isBridge()) { m = d; break; }
            }
            open(m.getDeclaringClass());
            m.setAccessible(true);
            METHODS.put(key, m);
        }
        return m;
    }

    private static Object get(Object o, String name) throws Exception { return field(o.getClass(), name).get(o); }

    private static Object call(Object o, String name, Object... args) throws Exception { return method(o.getClass(), name, args.length).invoke(o, args); }

    /** The members every call reads, as constants the JIT folds. Initialised on the first queue taken, when all of these classes exist and were proved. */
    private static final class Ops {
        static final MethodHandle INCREASES, STORAGE, SOURCE, RING, START, END, CLEAR, LEVEL, MIN_SECTION, SECTIONS, LAYER_AT, UPDATING, CHANGED, AFFECTED, ADD, COPY_LAYER, LOWEST, BYTES, VALUE, GET_BYTES,
            CHUNK, SECTION, ONLY_AIR, STATES, DATA, BITS, PALETTE, RAW, WIDTH, VALUE_FOR, SIZE, LIGHT_BLOCK, POS, DEBUG;
        static final Class<?> FULL, PACKED, ONE_KIND, SKY, BLOCK;

        static {
            try {
                ClassLoader l = game;
                String w = "net.minecraft.world.level.";
                Class<?> engine = of(l, w + "lighting.LightEngine"), storage = of(l, w + "lighting.LayerLightSectionStorage"), map = of(l, w + "lighting.DataLayerStorageMap"), layer = of(l, w + "chunk.DataLayer"),
                    access = of(l, w + "chunk.ChunkAccess"), section = of(l, w + "chunk.LevelChunkSection"), container = of(l, w + "chunk.PalettedContainer"), data = of(l, w + "chunk.PalettedContainer$Data"),
                    bits = of(l, "net.minecraft.util.BitStorage"), palette = of(l, w + "chunk.Palette"), state = of(l, w + "block.state.BlockBehaviour$BlockStateBase"), getter = of(l, w + "BlockGetter"),
                    pos = of(l, "net.minecraft.core.BlockPos"), source = of(l, w + "chunk.LightChunkGetter"), heights = of(l, w + "LevelHeightAccessor");
                SKY = of(l, w + "lighting.SkyLightEngine");
                BLOCK = of(l, w + "lighting.BlockLightEngine");
                FULL = of(l, w + "chunk.LevelChunk");
                PACKED = of(l, "net.minecraft.util.SimpleBitStorage");
                ONE_KIND = of(l, "net.minecraft.util.ZeroBitStorage");
                INCREASES = read(engine, "increaseQueue", Object.class); STORAGE = read(engine, "storage", Object.class); SOURCE = read(engine, "chunkSource", Object.class);
                Class<?> queue = engine.getDeclaredField("increaseQueue").getType(), set = storage.getDeclaredField("changedSections").getType();
                RING = read(queue, "array", long[].class); START = read(queue, "start", int.class); END = read(queue, "end", int.class);
                CLEAR = ask(queue, "clear", void.class);
                LEVEL = ask(source, "getLevel", Object.class);
                MIN_SECTION = ask(heights, "getMinSection", int.class); SECTIONS = ask(heights, "getSectionsCount", int.class);
                LAYER_AT = ask(storage, "getDataLayer", Object.class, long.class, boolean.class);
                UPDATING = read(storage, "updatingSectionData", Object.class); CHANGED = read(storage, "changedSections", Object.class); AFFECTED = read(storage, "sectionsAffectedByLightUpdates", Object.class);
                ADD = ask(set, "add", boolean.class, long.class);
                COPY_LAYER = ask(map, "copyDataLayer", Object.class, long.class);
                LOWEST = read(of(l, w + "lighting.SkyLightSectionStorage$SkyDataLayerStorageMap"), "currentLowestY", int.class);
                BYTES = read(layer, "data", byte[].class); VALUE = read(layer, "defaultValue", int.class); GET_BYTES = ask(layer, "getData", byte[].class);
                CHUNK = ask(source, "getChunkForLighting", Object.class, int.class, int.class);
                SECTION = ask(access, "getSection", Object.class, int.class);
                ONLY_AIR = ask(section, "hasOnlyAir", boolean.class);
                STATES = ask(section, "getStates", Object.class);
                DATA = read(container, "data", Object.class);
                BITS = read(data, "storage", Object.class); PALETTE = read(data, "palette", Object.class);
                RAW = ask(bits, "getRaw", long[].class); WIDTH = ask(bits, "getBits", int.class);
                VALUE_FOR = ask(palette, "valueFor", Object.class, int.class); SIZE = ask(palette, "getSize", int.class);
                LIGHT_BLOCK = ask(state, "getLightBlock", int.class, getter, pos);
                POS = MethodHandles.lookup().unreflectConstructor(pos.getConstructor(int.class, int.class, int.class)).asType(MethodType.methodType(Object.class, int.class, int.class, int.class));
                DEBUG = ask(of(l, w + "Level"), "isDebug", boolean.class);
            } catch (Throwable t) { throw new ExceptionInInitializerError(t); }
        }

        private static Class<?> of(ClassLoader l, String name) throws Exception { return Class.forName(name, false, l); }

        private static MethodHandle read(Class<?> c, String name, Class<?> type) throws Exception {
            return MethodHandles.lookup().unreflectGetter(field(c, name)).asType(MethodType.methodType(type, Object.class));
        }

        private static MethodHandle ask(Class<?> c, String name, Class<?> returns, Class<?>... args) throws Exception {
            Method m = null;
            for (Class<?> k = c; m == null && k != null; k = k.getSuperclass()) try { m = k.getDeclaredMethod(name, args); } catch (NoSuchMethodException e) { }
            if (m == null) m = c.getMethod(name, args);
            open(m.getDeclaringClass());
            m.setAccessible(true);
            Class<?>[] all = new Class<?>[args.length + 1];
            all[0] = Object.class;
            for (int i = 0; i < args.length; i++) all[i + 1] = args[i].isPrimitive() ? args[i] : Object.class;
            return MethodHandles.lookup().unreflect(m).asType(MethodType.methodType(returns, all));
        }
    }

    private static volatile ClassLoader game;
    /** Every class the kernel was ported from was proved, and {@link Ops} is there. */
    private static volatile boolean ready;

    private static String start(ClassLoader l) {
        for (String n : new String[] {"lighting.LightEngine", "lighting.SkyLightEngine", "lighting.BlockLightEngine", "lighting.LayerLightSectionStorage", "lighting.SkyLightSectionStorage", "lighting.BlockLightSectionStorage",
                "lighting.DataLayerStorageMap", "chunk.DataLayer", "chunk.PalettedContainer", "chunk.LevelChunkSection", "block.state.BlockBehaviour$BlockStateBase"})
            if (!PROVED.contains("net.minecraft.world.level." + n)) return n + " was not proved unchanged";
        synchronized (Light.class) {
            if (game == null) game = l;
            if (game != l) return "a second copy of the game";
            try { if (Ops.SKY == null) return "no engine"; } catch (Throwable t) { return "the game's members: " + (t.getCause() != null ? t.getCause() : t); }
        }
        ready = true;
        return null;
    }

    // ---- per-thread buffers ----

    private static ByteBuffer direct(int bytes) { return ByteBuffer.allocateDirect(bytes).order(ByteOrder.nativeOrder()); }

    private static final class Scratch {
        final ByteBuffer p = direct(10 * 8), queue = direct(QUEUE * 8), opacity = direct(CLASSES), shape = direct(CLASSES),
            occludes = direct(SHAPES * SHAPES * 6), raw = direct(1024 * 8), palette = direct(CLASSES);
        ByteBuffer state = direct(0), cells, light, changed, order, seen, affected;
        /** Block state to class. A state's light properties are fixed once its cache is built. */
        final IdentityHashMap<Object, Integer> classes = new IdentityHashMap<Object, Integer>();
        /** Face shapes by shape index and direction; index 0 is the empty shape. */
        final List<Object[]> faces = new ArrayList<Object[]>();
        /** States whose faces have the same boxes occlude alike, so they share a shape index, and a class at equal opacity. */
        final Map<String, Integer> geometry = new HashMap<String, Integer>(), shapedClasses = new HashMap<String, Integer>();
        int nextClass = 16;
        final long[] drained = new long[2 * QUEUE / 4];
        final byte[] air = new byte[4096];

        Scratch() {
            // classes 0..15: no occlusion shape, by opacity (max(1, lightBlock), so 0 is air too)
            for (int i = 0; i < 16; i++) opacity.put(i, (byte) Math.max(1, i));
        }

        void forget() {
            classes.clear();
            faces.clear();
            geometry.clear();
            shapedClasses.clear();
            nextClass = 16;
        }

        void size(int sections, int seenKeys) {
            if (state.capacity() < sections) {
                state = direct(sections);
                cells = direct(sections * 4096);
                light = direct(sections * 2048);
                changed = direct(sections);
                order = direct(sections * 4);
                seen = null;
            }
            if (seen == null || seen.capacity() < seenKeys) { seen = direct(seenKeys); affected = direct(seenKeys * 4); }
        }
    }

    private static final ThreadLocal<Scratch> SCRATCH = new ThreadLocal<Scratch>() {
        @Override protected Scratch initialValue() { return new Scratch(); }
    };

    private static final class Pending {
        Object engine;
        List<Long> sections;
        List<byte[]> light;
    }

    private static final ThreadLocal<Pending> PENDING = new ThreadLocal<Pending>();

    // ---- one call ----

    /**
     * Called where propagateIncreases starts counting. Empties the engine's increase queue and returns how many entries that
     * was, or leaves everything as it found it and returns 0 so the stock loop runs.
     */
    public static int increases(Object engine) {
        if (!Bridge.active() || SHADOW.disabled()) return 0;
        try {
            if (!ready) {
                if (((Number) call(get(engine, "increaseQueue"), "size")).intValue() == 0) return 0;
                String why = refused != null ? refused : start(engine.getClass().getClassLoader());
                if (why != null) return stock(why);
            }
            Object queue = (Object) Ops.INCREASES.invokeExact(engine);
            long[] ring = (long[]) Ops.RING.invokeExact(queue);
            int start = (int) Ops.START.invokeExact(queue), end = (int) Ops.END.invokeExact(queue), size = (end >= start ? end - start : end - start + ring.length) / 2;
            if (size == 0 || size < MIN_ENTRIES && !bright(ring, start, size)) return 0;
            boolean sky = engine.getClass() == Ops.SKY;
            if (!sky && engine.getClass() != Ops.BLOCK) return stock("unknown engine " + engine.getClass().getName());
            if (size > QUEUE / 4) return stock("more than " + QUEUE / 4 + " queued entries");
            Scratch s = SCRATCH.get();
            long[] in = s.drained;
            int first = end >= start ? end - start : ring.length - start;
            System.arraycopy(ring, start, in, 0, first);
            if (end < start) System.arraycopy(ring, 0, in, first, end);
            int done = propagate(engine, (Object) Ops.STORAGE.invokeExact(engine), sky, s, in, size);
            if (done > 0) Ops.CLEAR.invokeExact(queue);
            return done;
        } catch (Throwable t) {
            // the queue is only emptied after every write has landed
            return stock(t.toString());
        }
    }

    /** Whether a short queue still is a lot of work: a lamp of level 8 and more lights over two thousand blocks. */
    private static boolean bright(long[] ring, int start, int size) {
        for (int i = 0; i < size; i++) {
            int at = start + 2 * i + 1;
            long data = ring[at >= ring.length ? at - ring.length : at];
            if ((data & 2048) != 0 && (data & 15) >= 8) return true;
        }
        return false;
    }

    private static long sectionKey(int x, int y, int z) { return (x & 4194303L) << 42 | (y & 1048575L) | (z & 4194303L) << 20; }

    private static int propagate(Object engine, Object storage, boolean sky, Scratch s, long[] in, int size) throws Throwable {
        int minX = Integer.MAX_VALUE, minZ = minX, maxX = Integer.MIN_VALUE, maxZ = maxX;
        for (int i = 0; i < size; i++) {
            long pos = in[2 * i];
            int x = (int) (pos >> 38), z = (int) (pos << 26 >> 38);
            minX = Math.min(minX, x); maxX = Math.max(maxX, x); minZ = Math.min(minZ, z); maxZ = Math.max(maxZ, z);
        }
        Object source = (Object) Ops.SOURCE.invokeExact(engine), level = (Object) Ops.LEVEL.invokeExact(source);
        int minSection = (int) Ops.MIN_SECTION.invokeExact(level), levelSections = (int) Ops.SECTIONS.invokeExact(level);
        // one section past the queued blocks: light reaches 15 blocks
        int x0 = (minX >> 4) - 1, z0 = (minZ >> 4) - 1, y0 = minSection - 1;
        int nx = (maxX >> 4) - x0 + 2, nz = (maxZ >> 4) - z0 + 2, ny = levelSections + 2;
        long sections = (long) nx * ny * nz;
        if (sections > MAX_SECTIONS) return stock("queued entries span " + nx + "x" + nz + " chunks");
        int n = (int) sections, seenKeys = (nx + 2) * (ny + 2) * (nz + 2);
        s.size(n, seenKeys);
        zero(s.state, n);
        zero(s.changed, n);
        zero(s.seen, seenKeys);
        LongBuffer q = s.queue.asLongBuffer(), p = s.p.asLongBuffer();
        for (int i = 0; i < size; i++) {
            long pos = in[2 * i], data = in[2 * i + 1];
            long x = (pos >> 38) - 16L * x0, y = (pos << 52 >> 52) - 16L * y0, z = (pos << 26 >> 38) - 16L * z0;
            if (y < 0 || y >= 16L * ny) return stock("queued block outside the light sections");
            long section = ((y >> 4) * nz + (z >> 4)) * nx + (x >> 4);
            q.put(i, section << 12 | (y & 15) << 8 | (z & 15) << 4 | (x & 15) | data << 40);
        }
        long lowest = 0;
        if (sky) lowest = (int) Ops.LOWEST.invokeExact((Object) Ops.UPDATING.invokeExact(storage)) - (long) y0;
        long[] init = {nx, ny, nz, 0, size, lowest, sky ? 1 : 0, 0, 0, 0};
        for (int i = 0; i < init.length; i++) p.put(i, init[i]);
        while (true) {
            long r = LightNative.increases(Native.address(s.p), 10, Native.address(s.queue), QUEUE,
                Native.address(s.state), n, Native.address(s.cells), n * 4096L, Native.address(s.light), n * 2048L,
                Native.address(s.opacity), CLASSES, Native.address(s.shape), CLASSES, Native.address(s.occludes), SHAPES * SHAPES * 6L, SHAPES,
                Native.address(s.changed), n, Native.address(s.order), n, Native.address(s.seen), seenKeys, Native.address(s.affected), seenKeys) - 3;
            if (r == -3) return stock("Blood stopped inside the call");
            if (r == -1) break;
            if (r == -2) return stock("queue full");
            int i = (int) r, sx = x0 + i % nx, sy = y0 + i / (nx * nz), sz = z0 + i / nx % nz;
            Object layer = (Object) Ops.LAYER_AT.invokeExact(storage, sectionKey(sx, sy, sz), true);
            if (layer == null) { s.state.put(i, (byte) 1); continue; }
            copyLight(layer, s.light, i * 2048);
            try {
                copyCells(source, level, s, i * 4096, sx, sy - minSection, sz, levelSections);
            } catch (Unsupported e) {
                return stock(e.getMessage());
            }
            s.state.put(i, (byte) 2);
        }
        int done = (int) p.get(9), changed = (int) p.get(7), affected = (int) p.get(8);
        if (SHADOW.sample()) {
            Pending w = new Pending();
            w.engine = engine;
            List<Long> sectionsLoaded = new ArrayList<Long>();
            List<byte[]> lightLoaded = new ArrayList<byte[]>();
            for (int i = 0; i < n; i++) {
                if (s.state.get(i) != 2) continue;
                byte[] copy = new byte[2048];
                ByteBuffer b = s.light.duplicate();
                b.position(i * 2048);
                b.get(copy);
                sectionsLoaded.add(sectionKey(x0 + i % nx, y0 + i / (nx * nz), z0 + i / nx % nz));
                lightLoaded.add(copy);
            }
            w.sections = sectionsLoaded;
            w.light = lightLoaded;
            PENDING.set(w);
            return 0; // stock runs this call; after() compares
        }
        write(storage, s, x0, y0, z0, nx, nz, changed, affected);
        return done;
    }

    private static void write(Object storage, Scratch s, int x0, int y0, int z0, int nx, int nz, int changed, int affected) throws Throwable {
        Object changedSections = (Object) Ops.CHANGED.invokeExact(storage), affectedSections = (Object) Ops.AFFECTED.invokeExact(storage), map = (Object) Ops.UPDATING.invokeExact(storage);
        IntBuffer order = s.order.asIntBuffer(), keys = s.affected.asIntBuffer();
        ByteBuffer b = s.light.duplicate();
        for (int k = 0; k < changed; k++) {
            int i = order.get(k);
            long key = sectionKey(x0 + i % nx, y0 + i / (nx * nz), z0 + i / nx % nz);
            Object layer = (boolean) Ops.ADD.invokeExact(changedSections, key) ? (Object) Ops.COPY_LAYER.invokeExact(map, key) : (Object) Ops.LAYER_AT.invokeExact(storage, key, true);
            byte[] data = (byte[]) Ops.GET_BYTES.invokeExact(layer);
            b.position(i * 2048);
            b.get(data);
        }
        for (int k = 0; k < affected; k++) {
            int c = keys.get(k), ax = nx + 2, az = nz + 2;
            boolean ignored = (boolean) Ops.ADD.invokeExact(affectedSections, sectionKey(x0 - 1 + c % ax, y0 - 1 + c / (ax * az), z0 - 1 + c / ax % az));
        }
    }

    private static final byte[] ZEROS = new byte[8192];

    private static void zero(ByteBuffer b, int n) {
        ByteBuffer d = b.duplicate();
        d.clear();
        for (int i = 0; i < n; i += ZEROS.length) d.put(ZEROS, 0, Math.min(ZEROS.length, n - i));
    }

    /** Called where propagateIncreases returns: compares a sampled call's stock result with what Blood computed. */
    public static void after() {
        Pending w = PENDING.get();
        if (w == null) return;
        PENDING.remove();
        try {
            Object storage = (Object) Ops.STORAGE.invokeExact(w.engine);
            for (int k = 0; k < w.sections.size(); k++) {
                Object layer = (Object) Ops.LAYER_AT.invokeExact(storage, (long) w.sections.get(k), true);
                ByteBuffer stockLight = ByteBuffer.allocate(2048);
                copyLight(layer, stockLight, 0);
                if (!Arrays.equals(stockLight.array(), w.light.get(k))) {
                    SHADOW.mismatch("light section " + w.sections.get(k) + " differs from stock");
                    return;
                }
            }
            SHADOW.verified();
        } catch (Throwable t) {
            SHADOW.mismatch("could not compare with stock: " + t);
        }
    }

    // ---- the lamps of a chunk ----

    private static final Shadow LAMPS = Shadow.of("lighting.lamps");
    private static volatile String noLamps;
    /** This build of the game asks a block how it shines where it stands (NeoForge), not only what its state says. */
    public static volatile boolean standing;

    /** Something the lamp search stands in for is not the code it was written from. */
    public static void refuseLamps(String why) { if (noLamps == null) { noLamps = why; Log.info("lighting.lamps stays stock: " + why); } }

    private static final class Emits {
        static final MethodHandle DYNAMIC, AT, LEVEL, BLOCK, CHUNK_POS, X, Z, MUTABLE, SET, STOCK, PACKED_POS;
        static final Object NOWHERE, ZERO;
        static final Class<?>[] ARGS;
        static {
            try {
                ClassLoader l = game;
                String w = "net.minecraft.world.level.";
                Class<?> state = Ops.of(l, w + "block.state.BlockState"), getter = Ops.of(l, w + "BlockGetter"), pos = Ops.of(l, "net.minecraft.core.BlockPos"), mutable = Ops.of(l, "net.minecraft.core.BlockPos$MutableBlockPos"),
                    access = Ops.of(l, w + "chunk.ChunkAccess"), at = Ops.of(l, w + "ChunkPos"), base = Ops.of(l, w + "block.state.BlockBehaviour$BlockStateBase");
                DYNAMIC = standing ? Ops.ask(state, "hasDynamicLightEmission", boolean.class) : null;
                AT = standing ? Ops.ask(state, "getLightEmission", int.class, getter, pos) : null;
                LEVEL = Ops.ask(base, "getLightEmission", int.class);
                BLOCK = Ops.ask(base, "getBlock", Object.class);
                CHUNK_POS = Ops.ask(access, "getPos", Object.class);
                X = Ops.read(at, "x", int.class); Z = Ops.read(at, "z", int.class);
                MUTABLE = MethodHandles.lookup().unreflectConstructor(mutable.getConstructor()).asType(MethodType.methodType(Object.class));
                SET = Ops.ask(mutable, "set", Object.class, int.class, int.class, int.class);
                PACKED_POS = Ops.ask(pos, "asLong", long.class);
                STOCK = Ops.ask(access, "mchyper$lamps", void.class, java.util.function.BiConsumer.class);
                NOWHERE = field(Ops.of(l, w + "EmptyBlockGetter"), "INSTANCE").get(null);
                ZERO = field(pos, "ZERO").get(null);
                ARGS = new Class<?>[] { state, getter, pos };
            } catch (Throwable t) { throw new ExceptionInInitializerError(t); }
        }
    }

    /** Whether a class of block shines as its state says, wherever it is: NeoForge's default, which looks at nothing else. */
    private static final ClassValue<Boolean> STEADY = new ClassValue<Boolean>() {
        @Override protected Boolean computeValue(Class<?> c) {
            try { return c.getMethod("getLightEmission", Emits.ARGS).getDeclaringClass().getName().equals("net.neoforged.neoforge.common.extensions.IBlockExtension"); } catch (Throwable t) { return false; }
        }
    };
    private static final int DARK = 0, LIT = 1, ASK = 2;

    private static int shines(Object state) throws Throwable {
        Object block = (Object) Emits.BLOCK.invokeExact(state);
        return standing && !STEADY.get(block.getClass()) ? ASK : (int) Emits.LEVEL.invokeExact(state) != 0 ? LIT : DARK;
    }

    /**
     * Stands in for {@code ChunkAccess.findBlockLightSources}: hands on every block that shines, in the game's order. The game asks each of a section's 4096
     * blocks; here each of its kinds is asked once, and only the packed words that hold one that may shine are opened.
     */
    public static boolean lamps(Object chunk, java.util.function.BiConsumer<Object, Object> to) {
        if (noLamps != null || !ready || LAMPS.disabled()) return false;
        long[] at = new long[16];
        Object[] what = new Object[16];
        int n = 0;
        Object pos;
        try {
            pos = (Object) Emits.MUTABLE.invokeExact();
            Object where = (Object) Emits.CHUNK_POS.invokeExact(chunk);
            int x0 = (int) Emits.X.invokeExact(where) << 4, z0 = (int) Emits.Z.invokeExact(where) << 4, low = (int) Ops.MIN_SECTION.invokeExact(chunk), count = (int) Ops.SECTIONS.invokeExact(chunk);
            byte[] kinds = new byte[256];
            for (int i = 0; i < count; i++) {
                Object data = (Object) Ops.DATA.invokeExact((Object) Ops.STATES.invokeExact((Object) Ops.SECTION.invokeExact(chunk, i)));
                Object bits = (Object) Ops.BITS.invokeExact(data), palette = (Object) Ops.PALETTE.invokeExact(data);
                boolean one = bits.getClass() == Ops.ONE_KIND;
                if (!one && bits.getClass() != Ops.PACKED) { LAMPS.fallback(); return false; }
                int width = one ? 0 : (int) Ops.WIDTH.invokeExact(bits), states = (int) Ops.SIZE.invokeExact(palette);
                if (width > 8 || states > 256) { LAMPS.fallback(); return false; } // the palette is every block there is
                boolean any = false, open = false;
                for (int id = 0; id < states; id++) {
                    Object state = (Object) Ops.VALUE_FOR.invokeExact(palette, id);
                    int k = shines(state);
                    kinds[id] = (byte) k;
                    open |= k != DARK;
                    any |= k == LIT || standing && (boolean) Emits.DYNAMIC.invokeExact(state) || k == ASK && (int) Emits.AT.invokeExact(state, Emits.NOWHERE, Emits.ZERO) != 0;
                }
                if (!any || !open) continue; // what the game's own first look decides
                long[] raw = one ? null : (long[]) Ops.RAW.invokeExact(bits);
                int per = one ? 4096 : 64 / width;
                long ones = 0, mask = one ? 0 : (1L << width) - 1;
                if (!one) for (int k = 0; k < per; k++) ones |= 1L << k * width;
                for (int word = 0, cell = 0; cell < 4096; word++, cell += per) {
                    long v = one ? 0 : raw[word];
                    if (!one) {
                        long hit = 0;
                        for (int id = 0; id < states && hit == 0; id++) if (kinds[id] != DARK) { long x = v ^ ones * id; hit = x - ones & ~x & ones << width - 1; }
                        if (hit == 0) continue;
                    }
                    for (int k = 0; k < per && cell + k < 4096; k++, v >>>= width) {
                        int id = (int) (v & mask), c = cell + k;
                        if (kinds[id] == DARK) continue;
                        Object state = (Object) Ops.VALUE_FOR.invokeExact(palette, id), p = (Object) Emits.SET.invokeExact(pos, x0 + (c & 15), (low + i << 4) + (c >> 8), z0 + (c >> 4 & 15));
                        if (kinds[id] == ASK && (int) Emits.AT.invokeExact(state, chunk, p) == 0) continue;
                        if (n == at.length) { at = Arrays.copyOf(at, n * 2); what = Arrays.copyOf(what, n * 2); }
                        at[n] = (long) (c | i << 12);
                        what[n++] = state;
                    }
                }
            }
            if (LAMPS.sample()) {
                final long[] mine = new long[n];
                for (int i = 0; i < n; i++) {
                    Object p = (Object) Emits.SET.invokeExact(pos, x0 + (int) (at[i] & 15), (low << 4) + (int) (at[i] >> 8), z0 + (int) (at[i] >> 4 & 15));
                    mine[i] = (long) Emits.PACKED_POS.invokeExact(p);
                }
                final Object[] kept = what;
                final int[] seen = { 0, 0 };
                java.util.function.BiConsumer<Object, Object> check = new java.util.function.BiConsumer<Object, Object>() {
                    @Override public void accept(Object p, Object s) {
                        try { if (seen[0] >= mine.length || mine[seen[0]] != (long) Emits.PACKED_POS.invokeExact(p) || kept[seen[0]] != s) seen[1] = 1; } catch (Throwable t) { seen[1] = 1; }
                        seen[0]++;
                    }
                };
                Emits.STOCK.invokeExact(chunk, (Object) check);
                LAMPS.verified();
                if (seen[0] != n || seen[1] != 0) { LAMPS.mismatch(n + " lamps found in the chunk at " + x0 + " " + z0 + ", " + seen[0] + " by the game"); return false; }
            }
            for (int i = 0; i < n; i++) at[i] = (long) Emits.PACKED_POS.invokeExact((Object) Emits.SET.invokeExact(pos, x0 + (int) (at[i] & 15), (low << 4) + (int) (at[i] >> 8), z0 + (int) (at[i] >> 4 & 15)));
        } catch (Throwable t) {
            refuseLamps(t.toString());
            return false;
        }
        for (int i = 0; i < n; i++) {
            try { Object p = (Object) Emits.SET.invokeExact(pos, (int) (at[i] >> 38), (int) (at[i] << 52 >> 52), (int) (at[i] << 26 >> 38)); } catch (Throwable t) { throw new IllegalStateException(t); }
            to.accept(pos, what[i]);
        }
        return true;
    }

    // ---- reading the game ----

    /** Sections of one level throughout, as the game keeps them until a block of them changes. */
    private static final byte[][] EVEN = new byte[16][];
    static {
        for (int v = 0; v < 16; v++) Arrays.fill(EVEN[v] = new byte[2048], (byte) (v | v << 4));
    }

    private static void copyLight(Object layer, ByteBuffer to, int at) throws Throwable {
        byte[] data = (byte[]) Ops.BYTES.invokeExact(layer); // not getData(): that would turn a one-value layer into an array
        ByteBuffer b = to.duplicate();
        b.position(at);
        b.put(data != null ? data : EVEN[(int) Ops.VALUE.invokeExact(layer) & 15]);
    }

    private static void fill(ByteBuffer cells, int at, byte[] air, int cls) {
        Arrays.fill(air, (byte) cls);
        ByteBuffer b = cells.duplicate();
        b.position(at);
        b.put(air);
    }

    private static final ClassValue<Boolean> KNOWN_CHUNK = new ClassValue<Boolean>() { @Override protected Boolean computeValue(Class<?> c) { return PROVED.contains(c.getName()); } };

    /** The class of every block of one section, read the way LightEngine.getState reads it. */
    private static void copyCells(Object source, Object level, Scratch s, int at, int x, int index, int z, int count) throws Throwable {
        Object chunk = (Object) Ops.CHUNK.invokeExact(source, x, z);
        if (chunk == null) { fill(s.cells, at, s.air, 15); return; } // the engine reads bedrock
        if (!KNOWN_CHUNK.get(chunk.getClass())) throw new Unsupported("chunk class " + chunk.getClass().getName() + " was not proved unchanged");
        if (chunk.getClass() == Ops.FULL && (boolean) Ops.DEBUG.invokeExact(level)) throw new Unsupported("the debug world");
        if (index < 0 || index >= count) { fill(s.cells, at, s.air, 0); return; }
        Object section = (Object) Ops.SECTION.invokeExact(chunk, index);
        if ((boolean) Ops.ONLY_AIR.invokeExact(section)) { fill(s.cells, at, s.air, 0); return; }
        Object data = (Object) Ops.DATA.invokeExact((Object) Ops.STATES.invokeExact(section));
        Object bits = (Object) Ops.BITS.invokeExact(data), palette = (Object) Ops.PALETTE.invokeExact(data);
        if (bits.getClass() == Ops.ONE_KIND) {
            int only = classOf(s, (Object) Ops.VALUE_FOR.invokeExact(palette, 0), level);
            if (only == BY_POSITION) throw new Unsupported("a section of nothing but blocks whose shape depends on their place");
            fill(s.cells, at, s.air, only);
            return;
        }
        if (bits.getClass() != Ops.PACKED) throw new Unsupported("block storage " + bits.getClass().getName());
        long[] raw = (long[]) Ops.RAW.invokeExact(bits);
        int width = (int) Ops.WIDTH.invokeExact(bits);
        // wider palettes are the whole block registry: not worth a table per section
        if (width > 8 || raw.length > 1024) throw new Unsupported("a section with more than 256 block states");
        int states = (int) Ops.SIZE.invokeExact(palette);
        for (int id = 0; id < 1 << width; id++) s.palette.put(id, (byte) (id < states ? classOf(s, (Object) Ops.VALUE_FOR.invokeExact(palette, id), level) : 0));
        LongBuffer to = s.raw.asLongBuffer();
        to.put(raw);
        if (LightNative.unpack(Native.address(s.raw), raw.length, width, Native.address(s.palette), 1 << width, Native.address(s.cells) + at, 4096) < 1) throw new Unsupported("Blood stopped inside the call");
        boolean byPosition = false;
        for (int id = 0; id < states; id++) byPosition |= s.palette.get(id) == (byte) BY_POSITION;
        if (byPosition) positioned(s, at, x, index + (int) Ops.MIN_SECTION.invokeExact(level), z, raw, width, palette, level);
    }

    /** Blocks without a light cache (pointed dripstone, whose shape shifts from place to place) are asked where they stand, as the game asks them. */
    private static void positioned(Scratch s, int at, int x, int y, int z, long[] raw, int width, Object palette, Object level) throws Throwable {
        int perLong = 64 / width;
        for (int i = 0; i < 4096; i++) {
            if (s.cells.get(at + i) != (byte) BY_POSITION) continue;
            Object state = (Object) Ops.VALUE_FOR.invokeExact(palette, (int) (raw[i / perLong] >>> i % perLong * width & (1L << width) - 1));
            Object pos = (Object) Ops.POS.invokeExact(x * 16 + (i & 15), y * 16 + (i >> 8), z * 16 + (i >> 4 & 15));
            int opacity = Math.max(1, (int) Ops.LIGHT_BLOCK.invokeExact(state, level, pos));
            if (opacity > 15) throw new Unsupported("light block " + opacity);
            s.cells.put(at + i, (byte) opacity);
        }
    }

    private static int classOf(Scratch s, Object state, Object level) throws Exception {
        Integer known = s.classes.get(state);
        if (known != null) return known;
        Object zero = field(method(state.getClass(), "getLightBlock", 2).getParameterTypes()[1], "ZERO").get(null);
        int opacity = Math.max(1, (Integer) call(state, "getLightBlock", level, zero));     // first: ModernFix fills the cache when a state is first asked
        // without a cache the game asks the block, which may answer differently by position
        if (get(state, "cache") == null) {
            if ((Boolean) call(state, "canOcclude") && (Boolean) call(state, "useShapeForLightOcclusion")) throw new Unsupported("a block whose light-blocking faces depend on its place: " + state);
            if ((Boolean) call(state, "hasBlockEntity")) throw new Unsupported("a block whose shape depends on what is stored in it: " + state);
            s.classes.put(state, BY_POSITION);
            return BY_POSITION;
        }
        if (opacity > 15) throw new Unsupported("light block " + opacity);
        int c = opacity;
        if ((Boolean) call(state, "canOcclude") && (Boolean) call(state, "useShapeForLightOcclusion")) c = shaped(s, state, level, zero, opacity);
        s.classes.put(state, c);
        return c;
    }

    /** A new class with its own face shapes, and whether each pair of faces occludes. */
    private static int shaped(Scratch s, Object state, Object level, Object zero, int opacity) throws Exception {
        Method face = method(state.getClass(), "getFaceOcclusionShape", 3);
        Object[] directions = face.getParameterTypes()[2].getEnumConstants();
        ClassLoader loader = face.getDeclaringClass().getClassLoader();
        Class<?> shapes = Class.forName("net.minecraft.world.phys.shapes.Shapes", true, loader);
        Method occludes = method(shapes, "faceShapeOccludes", 2);
        if (s.faces.isEmpty()) {
            Object[] empty = new Object[6];
            Arrays.fill(empty, method(shapes, "empty", 0).invoke(null));
            s.faces.add(empty);
        }
        Object[] mine = new Object[6];
        StringBuilder boxes = new StringBuilder();
        for (int d = 0; d < 6; d++) {
            mine[d] = face.invoke(state, level, zero, directions[d]);
            boxes.append(method(mine[d].getClass(), "toAabbs", 0).invoke(mine[d])).append(';');
        }
        String shapeKey = boxes.toString(), classKey = opacity + shapeKey;
        Integer same = s.shapedClasses.get(classKey);
        if (same != null) return same;
        Integer index = s.geometry.get(shapeKey);
        int c = s.nextClass;
        if (c >= BY_POSITION || index == null && s.faces.size() >= SHAPES) {
            s.forget(); // the tables start over on the next call
            throw new Unsupported("more distinct occlusion shapes in one region than the tables hold");
        }
        if (index == null) {
            index = s.faces.size();
            s.faces.add(mine);
            for (int other = 0; other <= index; other++) {
                Object[] theirs = s.faces.get(other);
                for (int d = 0; d < 6; d++) {
                    s.occludes.put((index * SHAPES + other) * 6 + d, (byte) ((Boolean) occludes.invoke(null, mine[d], theirs[d ^ 1]) ? 1 : 0));
                    s.occludes.put((other * SHAPES + index) * 6 + d, (byte) ((Boolean) occludes.invoke(null, theirs[d], mine[d ^ 1]) ? 1 : 0));
                }
            }
            s.geometry.put(shapeKey, index);
        }
        s.shapedClasses.put(classKey, c);
        s.opacity.put(c, (byte) opacity);
        s.shape.put(c, (byte) (int) index);
        s.nextClass++;
        return c;
    }
}
