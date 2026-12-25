// Lighting: the increase half of LightEngine.runLightUpdates in Blood (blood-dropin/lighting.blood). This copies the sections
// the kernel asks for out of the game, and writes the changed light back the way setStoredLevel does.
package mchyper.bridge;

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

    /** getDataLayer(long, boolean): the storage has a second two-argument overload. */
    private static Method layerGetter(Object storage) throws Exception {
        String key = storage.getClass().getName() + "#getDataLayer(long,boolean)";
        Method m = METHODS.get(key);
        for (Class<?> k = storage.getClass(); m == null && k != null; k = k.getSuperclass()) {
            try { m = k.getDeclaredMethod("getDataLayer", long.class, boolean.class); } catch (NoSuchMethodException e) { continue; }
            open(k);
            m.setAccessible(true);
            METHODS.put(key, m);
        }
        return m;
    }

    private static Object get(Object o, String name) throws Exception { return field(o.getClass(), name).get(o); }

    private static Object call(Object o, String name, Object... args) throws Exception { return method(o.getClass(), name, args.length).invoke(o, args); }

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
        java.lang.reflect.Constructor<?> pos;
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
            Class<?> kind = engine.getClass();
            Object queue = get(engine, "increaseQueue");
            int size = (Integer) call(queue, "size") / 2;
            if (size < MIN_ENTRIES) return 0;
            String why = refused;
            if (why != null) return stock(why);
            boolean sky = kind.getName().equals("net.minecraft.world.level.lighting.SkyLightEngine");
            if (!sky && !kind.getName().equals("net.minecraft.world.level.lighting.BlockLightEngine")) return stock("unknown engine " + kind.getName());
            Object storage = get(engine, "storage");
            for (String n : new String[] {"LightEngine", sky ? "SkyLightEngine" : "BlockLightEngine", "LayerLightSectionStorage",
                    sky ? "SkyLightSectionStorage" : "BlockLightSectionStorage", "DataLayerStorageMap"})
                if (!PROVED.contains("net.minecraft.world.level.lighting." + n)) return stock(n + " was not proved unchanged");
            for (String n : new String[] {"chunk.DataLayer", "chunk.PalettedContainer", "chunk.LevelChunkSection", "block.state.BlockBehaviour$BlockStateBase"})
                if (!PROVED.contains("net.minecraft.world.level." + n)) return stock(n + " was not proved unchanged");
            if (size > QUEUE / 4) return stock("more than " + QUEUE / 4 + " queued entries");
            return run(engine, storage, sky, queue, size);
        } catch (Throwable t) {
            // the queue is only emptied after every write has landed
            return stock(t.toString());
        }
    }

    /** The queue's ring as (position, data) pairs in order, read without taking anything out of it. */
    private static int run(Object engine, Object storage, boolean sky, Object queue, int size) throws Exception {
        Scratch s = SCRATCH.get();
        long[] in = s.drained, ring = (long[]) get(queue, "array");
        int start = (Integer) get(queue, "start"), end = (Integer) get(queue, "end");
        int first = end >= start ? end - start : ring.length - start;
        System.arraycopy(ring, start, in, 0, first);
        if (end < start) System.arraycopy(ring, 0, in, first, end);
        int done = propagate(engine, storage, sky, s, in, size);
        if (done > 0) call(queue, "clear");
        return done;
    }

    private static long sectionKey(int x, int y, int z) { return (x & 4194303L) << 42 | (y & 1048575L) | (z & 4194303L) << 20; }

    private static int propagate(Object engine, Object storage, boolean sky, Scratch s, long[] in, int size) throws Exception {
        int minX = Integer.MAX_VALUE, minZ = minX, maxX = Integer.MIN_VALUE, maxZ = maxX;
        for (int i = 0; i < size; i++) {
            long pos = in[2 * i];
            int x = (int) (pos >> 38), z = (int) (pos << 26 >> 38);
            minX = Math.min(minX, x); maxX = Math.max(maxX, x); minZ = Math.min(minZ, z); maxZ = Math.max(maxZ, z);
        }
        Object source = get(engine, "chunkSource");
        Object level = call(source, "getLevel");
        int minSection = (Integer) call(level, "getMinSection"), levelSections = (Integer) call(level, "getSectionsCount");
        // one section past the queued blocks: light reaches 15 blocks
        int x0 = (minX >> 4) - 1, z0 = (minZ >> 4) - 1, y0 = minSection - 1;
        int nx = (maxX >> 4) - x0 + 2, nz = (maxZ >> 4) - z0 + 2, ny = levelSections + 2;
        long sections = (long) nx * ny * nz;
        if (sections > MAX_SECTIONS) return stock("queued entries span " + nx + "x" + nz + " chunks");
        int n = (int) sections, seenKeys = (nx + 2) * (ny + 2) * (nz + 2);
        s.size(n, seenKeys);
        for (int i = 0; i < n; i++) { s.state.put(i, (byte) 0); s.changed.put(i, (byte) 0); }
        for (int i = 0; i < seenKeys; i++) s.seen.put(i, (byte) 0);
        LongBuffer q = s.queue.asLongBuffer(), p = s.p.asLongBuffer();
        for (int i = 0; i < size; i++) {
            long pos = in[2 * i], data = in[2 * i + 1];
            long x = (pos >> 38) - 16L * x0, y = (pos << 52 >> 52) - 16L * y0, z = (pos << 26 >> 38) - 16L * z0;
            if (y < 0 || y >= 16L * ny) return stock("queued block outside the light sections");
            long section = ((y >> 4) * nz + (z >> 4)) * nx + (x >> 4);
            q.put(i, section << 12 | (y & 15) << 8 | (z & 15) << 4 | (x & 15) | data << 40);
        }
        long lowest = 0;
        if (sky) lowest = (Integer) get(get(storage, "updatingSectionData"), "currentLowestY") - (long) y0;
        long[] init = {nx, ny, nz, 0, size, lowest, sky ? 1 : 0, 0, 0, 0};
        for (int i = 0; i < init.length; i++) p.put(i, init[i]);
        Method layerAt = layerGetter(storage);
        while (true) {
            long r = LightNative.increases(Native.address(s.p), 10, Native.address(s.queue), QUEUE,
                Native.address(s.state), n, Native.address(s.cells), n * 4096L, Native.address(s.light), n * 2048L,
                Native.address(s.opacity), CLASSES, Native.address(s.shape), CLASSES, Native.address(s.occludes), SHAPES * SHAPES * 6L, SHAPES,
                Native.address(s.changed), n, Native.address(s.order), n, Native.address(s.seen), seenKeys, Native.address(s.affected), seenKeys) - 3;
            if (r == -3) return stock("Blood stopped inside the call");
            if (r == -1) break;
            if (r == -2) return stock("queue full");
            int i = (int) r, sx = x0 + i % nx, sy = y0 + i / (nx * nz), sz = z0 + i / nx % nz;
            Object layer = layerAt.invoke(storage, sectionKey(sx, sy, sz), true);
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

    private static void write(Object storage, Scratch s, int x0, int y0, int z0, int nx, int nz, int changed, int affected) throws Exception {
        Object changedSections = get(storage, "changedSections"), affectedSections = get(storage, "sectionsAffectedByLightUpdates"),
            map = get(storage, "updatingSectionData");
        Method add = method(changedSections.getClass(), "add", 1), copy = method(map.getClass(), "copyDataLayer", 1),
            layerAt = layerGetter(storage);
        if (add.getParameterTypes()[0] != long.class) add = longAdd(changedSections);
        IntBuffer order = s.order.asIntBuffer(), keys = s.affected.asIntBuffer();
        for (int k = 0; k < changed; k++) {
            int i = order.get(k);
            long key = sectionKey(x0 + i % nx, y0 + i / (nx * nz), z0 + i / nx % nz);
            Object layer = (Boolean) add.invoke(changedSections, key) ? copy.invoke(map, key) : layerAt.invoke(storage, key, true);
            byte[] data = (byte[]) method(layer.getClass(), "getData", 0).invoke(layer);
            ByteBuffer b = s.light.duplicate();
            b.position(i * 2048);
            b.get(data);
        }
        Method mark = longAdd(affectedSections);
        for (int k = 0; k < affected; k++) {
            int c = keys.get(k), ax = nx + 2, az = nz + 2;
            mark.invoke(affectedSections, sectionKey(x0 - 1 + c % ax, y0 - 1 + c / (ax * az), z0 - 1 + c / ax % az));
        }
    }

    private static Method longAdd(Object set) throws Exception {
        String key = set.getClass().getName() + "#add(long)";
        Method m = METHODS.get(key);
        if (m == null) {
            m = set.getClass().getMethod("add", long.class);
            open(set.getClass());
            m.setAccessible(true);
            METHODS.put(key, m);
        }
        return m;
    }

    /** Called where propagateIncreases returns: compares a sampled call's stock result with what Blood computed. */
    public static void after() {
        Pending w = PENDING.get();
        if (w == null) return;
        PENDING.remove();
        try {
            Object engine = w.engine;
            Object storage = get(engine, "storage");
            Method layerAt = layerGetter(storage);
            for (int k = 0; k < w.sections.size(); k++) {
                Object layer = layerAt.invoke(storage, w.sections.get(k), true);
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

    // ---- reading the game ----

    private static void copyLight(Object layer, ByteBuffer to, int at) throws Exception {
        byte[] data = (byte[]) get(layer, "data"); // not getData(): that would turn a one-value layer into an array
        ByteBuffer b = to.duplicate();
        b.position(at);
        if (data == null) {
            int v = (Integer) get(layer, "defaultValue");
            byte both = (byte) (v | v << 4);
            data = new byte[2048];
            Arrays.fill(data, both);
        }
        b.put(data);
    }

    private static void fill(ByteBuffer cells, int at, byte[] air, int cls) {
        Arrays.fill(air, (byte) cls);
        ByteBuffer b = cells.duplicate();
        b.position(at);
        b.put(air);
    }

    /** The class of every block of one section, read the way LightEngine.getState reads it. */
    private static void copyCells(Object source, Object level, Scratch s, int at, int x, int index, int z, int count) throws Exception {
        Object chunk = method(source.getClass(), "getChunkForLighting", 2).invoke(source, x, z);
        if (chunk == null) { fill(s.cells, at, s.air, 15); return; } // the engine reads bedrock
        String kind = chunk.getClass().getName();
        if (!PROVED.contains(kind)) throw new Unsupported("chunk class " + kind + " was not proved unchanged");
        if (kind.endsWith(".LevelChunk") && (Boolean) call(level, "isDebug")) throw new Unsupported("the debug world");
        if (index < 0 || index >= count) { fill(s.cells, at, s.air, 0); return; }
        Object section = method(chunk.getClass(), "getSection", 1).invoke(chunk, index);
        if ((Boolean) call(section, "hasOnlyAir")) { fill(s.cells, at, s.air, 0); return; }
        Object data = get(call(section, "getStates"), "data");
        Object bits = get(data, "storage"), palette = get(data, "palette");
        Method valueFor = method(palette.getClass(), "valueFor", 1);
        String layout = bits.getClass().getName();
        if (layout.equals("net.minecraft.util.ZeroBitStorage")) {
            int only = classOf(s, valueFor.invoke(palette, 0), level);
            if (only == BY_POSITION) throw new Unsupported("a section of nothing but blocks whose shape depends on their place");
            fill(s.cells, at, s.air, only);
            return;
        }
        if (!layout.equals("net.minecraft.util.SimpleBitStorage")) throw new Unsupported("block storage " + layout);
        long[] raw = (long[]) call(bits, "getRaw");
        int width = (Integer) call(bits, "getBits");
        // wider palettes are the whole block registry: not worth a table per section
        if (width > 8 || raw.length > 1024) throw new Unsupported("a section with more than 256 block states");
        int states = (Integer) call(palette, "getSize");
        for (int id = 0; id < 1 << width; id++) s.palette.put(id, (byte) (id < states ? classOf(s, valueFor.invoke(palette, id), level) : 0));
        LongBuffer to = s.raw.asLongBuffer();
        to.put(raw);
        if (LightNative.unpack(Native.address(s.raw), raw.length, width, Native.address(s.palette), 1 << width, Native.address(s.cells) + at, 4096) < 1) throw new Unsupported("Blood stopped inside the call");
        boolean byPosition = false;
        for (int id = 0; id < states; id++) byPosition |= s.palette.get(id) == (byte) BY_POSITION;
        if (byPosition) positioned(s, at, x, index + (Integer) call(level, "getMinSection"), z, raw, width, palette, valueFor, level);
    }

    /** Blocks without a light cache (pointed dripstone, whose shape shifts from place to place) are asked where they stand, as the game asks them. */
    private static void positioned(Scratch s, int at, int x, int y, int z, long[] raw, int width, Object palette, Method valueFor, Object level) throws Exception {
        int perLong = 64 / width;
        for (int i = 0; i < 4096; i++) {
            if (s.cells.get(at + i) != (byte) BY_POSITION) continue;
            Object state = valueFor.invoke(palette, (int) (raw[i / perLong] >>> i % perLong * width & (1L << width) - 1));
            Object pos = s.pos.newInstance(x * 16 + (i & 15), y * 16 + (i >> 8), z * 16 + (i >> 4 & 15));
            int opacity = Math.max(1, (Integer) call(state, "getLightBlock", level, pos));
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
            if (s.pos == null) s.pos = zero.getClass().getConstructor(int.class, int.class, int.class);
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
