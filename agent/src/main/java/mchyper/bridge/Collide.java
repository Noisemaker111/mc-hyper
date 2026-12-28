// Block collision: which blocks around a moving box can matter, answered by Blood (blood-dropin/collision.blood) from bit maps of the
// sections, so the game reads only those. The blocks that matter still run the game's own code, mods' hooks included, in its order.
package mchyper.bridge;

import java.lang.invoke.*;
import java.lang.ref.*;
import java.lang.reflect.*;
import java.nio.*;
import java.util.*;
import java.util.concurrent.ConcurrentHashMap;
import mchyper.agent.Log;

public final class Collide {
    private Collide() {}

    private static final Shadow SHADOW = Shadow.of("entity-tick.block-collision");
    /** Sections with a map at once; past that, boxes there stay stock. 8 KB each. */
    static final int SLOTS = 8192, WORDS = 1024, KINDS = 448, ACTS = 960;
    /** How often each map changed in what {@link Moves#changed} tells of. */
    static final int[] CHANGED = new int[SLOTS + 1];
    private static final Set<String> PROVED = Collections.newSetFromMap(new ConcurrentHashMap<String, Boolean>());
    /** Classes the patch must have proved before anything runs here. */
    private static final String[] NEEDED = { "net.minecraft.world.level.BlockCollisions", "net.minecraft.core.Cursor3D", "net.minecraft.world.level.chunk.LevelChunk", "net.minecraft.world.level.chunk.LevelChunkSection", "net.minecraft.world.level.chunk.PalettedContainer" };
    private static volatile String refused;
    private static volatile boolean ready;
    private static Class<?> game;
    /** The one thread that builds and reads maps: a full chunk's blocks change on its level's thread. */
    private static volatile Thread owner;

    public static void proved(String simpleName) { PROVED.add(simpleName); }

    public static void refuse(String why) {
        if (refused == null) { refused = why; Log.info("block collision stays stock: " + why); }
    }

    // ---- maps ----

    private static final class Maps {
        static final ByteBuffer BYTES = ByteBuffer.allocateDirect(SLOTS * WORDS * 8).order(ByteOrder.nativeOrder());
        static final LongBuffer AT = BYTES.asLongBuffer();
        static final long ADDRESS = Native.address(BYTES);
        static final ReferenceQueue<Object> GONE = new ReferenceQueue<Object>();
        static final Map<Reference<?>, Integer> HELD = new HashMap<Reference<?>, Integer>();
        static final int[] FREE = new int[SLOTS];
        static int free;
        static { for (int i = SLOTS; i > 0; i--) FREE[free++] = i; }
        static final ByteBuffer Q = ByteBuffer.allocateDirect(14 * 4).order(ByteOrder.nativeOrder()), OUT = ByteBuffer.allocateDirect(16).order(ByteOrder.nativeOrder());
        static final long QA = Native.address(Q), OA = Native.address(OUT);
    }

    /** The game's members as constants the JIT folds. Initialised on the first query, when all of these classes exist. */
    private static final class Ops {
        static final MethodHandle X, Y, Z, W, H, D, INDEX, ADVANCE, STATE, SET_STATE, M0, SET_M0, M1, SET_M1, CHUNK, WORLD, CONTEXT, POS, SET_POS,
            SECTIONS, MIN_Y, LEVEL, DEBUG, ONLY_AIR, STATES, SLOT, SET_SLOT, AT, AIR, LARGE, BLOCK, SHAPE, EMPTY, BLOCK_STATE, SOLID, DATA, STORAGE, PALETTE, BITS, RAW, VALUE;
        static final Class<?> FULL, PROTO, AIR_BLOCK, REGION, BEHAVIOUR, LIQUID, PACKED, ONE_KIND;
        static final Class<?>[] SHAPE_ARGS;
        static final Object PISTON;

        static {
            try {
                ClassLoader l = game.getClassLoader();
                String w = "net.minecraft.world.level.";
                Class<?> cursor = Class.forName("net.minecraft.core.Cursor3D", false, l), access = Class.forName(w + "chunk.ChunkAccess", false, l),
                    section = Class.forName(w + "chunk.LevelChunkSection", false, l), container = Class.forName(w + "chunk.PalettedContainer", false, l),
                    base = Class.forName(w + "block.state.BlockBehaviour$BlockStateBase", false, l),
                    mutable = Class.forName("net.minecraft.core.BlockPos$MutableBlockPos", false, l), level = Class.forName(w + "Level", false, l),
                    getter = Class.forName(w + "BlockGetter", false, l), pos = Class.forName("net.minecraft.core.BlockPos", false, l),
                    context = Class.forName("net.minecraft.world.phys.shapes.CollisionContext", false, l), blocks = Class.forName(w + "block.Blocks", false, l);
                FULL = Class.forName(w + "chunk.LevelChunk", false, l);
                PROTO = Class.forName(w + "chunk.ProtoChunk", false, l);
                AIR_BLOCK = Class.forName(w + "block.AirBlock", false, l);
                Class<?> region = null;
                try { region = Class.forName("net.minecraft.server.level.WorldGenRegion", false, l); } catch (ClassNotFoundException e) { }
                REGION = region;
                X = get(cursor, "originX", int.class); Y = get(cursor, "originY", int.class); Z = get(cursor, "originZ", int.class);
                W = get(cursor, "width", int.class); H = get(cursor, "height", int.class); D = get(cursor, "depth", int.class);
                INDEX = set(cursor, "index", int.class);
                ADVANCE = call(cursor, "advance", boolean.class);
                STATE = get(game, "mchyper$state", int.class); SET_STATE = set(game, "mchyper$state", int.class);
                M0 = get(game, "mchyper$m0", long.class); SET_M0 = set(game, "mchyper$m0", long.class);
                M1 = get(game, "mchyper$m1", long.class); SET_M1 = set(game, "mchyper$m1", long.class);
                CHUNK = call(game, "getChunk", Object.class, int.class, int.class);
                WORLD = get(game, "collisionGetter", Object.class);
                CONTEXT = get(game, "context", Object.class);
                POS = get(game, "pos", Object.class);
                SET_POS = call(mutable, "set", Object.class, int.class, int.class, int.class);
                SECTIONS = call(access, "getSections", Object[].class);
                MIN_Y = call(access, "getMinBuildHeight", int.class);
                LEVEL = get(FULL, "level", Object.class);
                DEBUG = call(level, "isDebug", boolean.class);
                ONLY_AIR = call(section, "hasOnlyAir", boolean.class);
                STATES = get(section, "states", Object.class);
                SLOT = get(container, "mchyper$slot", int.class); SET_SLOT = set(container, "mchyper$slot", int.class);
                AT = call(container, "get", Object.class, int.class);
                Class<?> data = Class.forName(w + "chunk.PalettedContainer$Data", false, l), storage = Class.forName("net.minecraft.util.BitStorage", false, l);
                DATA = get(container, "data", Object.class);
                STORAGE = call(data, "storage", Object.class);
                PALETTE = call(data, "palette", Object.class);
                BITS = call(storage, "getBits", int.class);
                RAW = call(storage, "getRaw", long[].class);
                VALUE = call(Class.forName(w + "chunk.Palette", false, l), "valueFor", Object.class, int.class);
                PACKED = Class.forName("net.minecraft.util.SimpleBitStorage", false, l);
                ONE_KIND = Class.forName("net.minecraft.util.ZeroBitStorage", false, l);
                AIR = call(base, "isAir", boolean.class);
                LARGE = call(base, "hasLargeCollisionShape", boolean.class);
                BLOCK = call(base, "getBlock", Object.class);
                Method shape = base.getMethod("getCollisionShape", getter, pos, context);
                open(base);
                shape.setAccessible(true);
                SHAPE = MethodHandles.lookup().unreflect(shape).asType(MethodType.methodType(Object.class, Object.class, Object.class, Object.class, Object.class));
                EMPTY = call(shape.getReturnType(), "isEmpty", boolean.class);
                BLOCK_STATE = MethodHandles.lookup().unreflect(accessible(getter.getMethod("getBlockState", pos))).asType(MethodType.methodType(Object.class, Object.class, Object.class));
                BEHAVIOUR = Class.forName(w + "block.state.BlockBehaviour", false, l);
                LIQUID = Class.forName(w + "block.LiquidBlock", false, l);
                SHAPE_ARGS = new Class<?>[] { Class.forName(w + "block.state.BlockState", false, l), getter, pos, context };
                SOLID = get(BEHAVIOUR, "hasCollision", boolean.class);
                PISTON = ((Field) accessible(blocks.getField("MOVING_PISTON"))).get(null);
            } catch (Throwable t) { throw new ExceptionInInitializerError(t); }
        }

        private static void open(Class<?> c) throws Exception {
            try { Class.forName("mchyper.agent.Opens").getMethod("open", Class.class, Class.class).invoke(null, c, Collide.class); }
            catch (ClassNotFoundException java8) { /* no modules to open */ }
        }

        private static <T extends AccessibleObject & Member> T accessible(T m) throws Exception { open(m.getDeclaringClass()); m.setAccessible(true); return m; }

        private static MethodHandle get(Class<?> c, String name, Class<?> type) throws Exception {
            return MethodHandles.lookup().unreflectGetter(accessible(c.getDeclaredField(name))).asType(MethodType.methodType(type, Object.class));
        }

        private static MethodHandle set(Class<?> c, String name, Class<?> type) throws Exception {
            return MethodHandles.lookup().unreflectSetter(accessible(c.getDeclaredField(name))).asType(MethodType.methodType(void.class, Object.class, type));
        }

        private static MethodHandle call(Class<?> c, String name, Class<?> returns, Class<?>... args) throws Exception {
            Method m = null;
            for (Class<?> k = c; m == null && k != null; k = k.getSuperclass()) try { m = k.getDeclaredMethod(name, args); } catch (NoSuchMethodException e) { }
            if (m == null) m = c.getMethod(name, args);
            List<Class<?>> all = new ArrayList<Class<?>>(Arrays.asList(args));
            all.add(0, Object.class);
            return MethodHandles.lookup().unreflect(accessible(m)).asType(MethodType.methodType(returns, all));
        }
    }

    /** What a block's class leaves to the game's own code: 3 its collision shape and its shape (a whole cube), 1 only its collision shape, 4 it is a liquid as the game has it, 0 none of these. */
    private static final ClassValue<Integer> PLAIN_SHAPE = new ClassValue<Integer>() {
        @Override protected Integer computeValue(Class<?> c) {
            try {
                Class<?> by = from(c, "getCollisionShape");
                return by == Ops.BEHAVIOUR ? from(c, "getShape") == by ? 3 : 1 : by == Ops.LIQUID && Moves.liquids(by) ? 4 : 0;
            } catch (Throwable t) { return 0; }
        }
        private Class<?> from(Class<?> c, String name) {
            for (; c != null; c = c.getSuperclass()) for (Method m : c.getDeclaredMethods())
                if (m.getName().equals(name) && Arrays.equals(m.getParameterTypes(), Ops.SHAPE_ARGS)) return c;
            return null;
        }
    };

    /** Which planes a state is in: bit 0 not air, bit 1 larger than its cell, bit 2 moving piston, bit 3 a whole cube, bit 4 a shape only the game can say. A liquid is in neither of the last two: it stops only what can stand on it, and that is asked of the mover. Bit 5 holds a fluid, bit 6 worries a path beside it. Bits 8 to 15 are its kind to a path, bit 16 does something to a body inside it. */
    private static int planes(Object state) throws Throwable {
        Object block = (Object) Ops.BLOCK.invokeExact(state);
        int own = PLAIN_SHAPE.get(block.getClass());
        boolean solid = own != 0 && own != 4 && (boolean) Ops.SOLID.invokeExact(block);
        Around.Looks looks = Around.looks;
        return (looks == null || looks.acts(state) ? 1 << 16 : 0) | (looks == null ? 255 : looks.kind(state)) << 8 | (looks == null || looks.fluid(state) ? 32 : 0) | (looks == null || looks.hazard(state) ? 64 : 0) | (own == 0 || solid && own != 3 ? 16 : solid ? 8 : 0) | ((boolean) Ops.AIR.invokeExact(state) && block.getClass() == Ops.AIR_BLOCK ? 0 : 1) | ((boolean) Ops.LARGE.invokeExact(state) ? 2 : 0) | (block == Ops.PISTON ? 4 : 0);
    }

    /** Whether the block changed in being air, a fluid or a block that acts. */
    private static boolean put(int slot, int cell, int planes) {
        boolean other = false;
        int at = (slot - 1) * WORDS + (cell >> 6);
        long bit = 1L << cell;
        Maps.BYTES.put(((slot - 1) * WORDS + KINDS) * 8 + cell, (byte) (planes >> 8));
        for (int p = 0; p < 8; p++, at += 64) {
            if (p == 7) at = (slot - 1) * WORDS + ACTS + (cell >> 6);
            long was = Maps.AT.get(at), now = (planes >> (p == 7 ? 16 : p) & 1) != 0 ? was | bit : was & ~bit;
            if (was == now) continue;
            Maps.AT.put(at, now);
            other |= p == 0 || p == 5 || p == 7;
        }
        return other;
    }

    /** The section's map, built on its first use; 0 when all are taken. */
    private static int slot(Object states) throws Throwable {
        int have = (int) Ops.SLOT.invokeExact(states);
        if (have != 0) return have;
        synchronized (Maps.class) {
            for (Reference<?> r; (r = Maps.GONE.poll()) != null; ) Maps.FREE[Maps.free++] = Maps.HELD.remove(r);
            if (Maps.free == 0) return 0;
            int slot = Maps.FREE[--Maps.free];
            Maps.HELD.put(new WeakReference<Object>(states, Maps.GONE), slot);
            fill(states, slot);
            Ops.SET_SLOT.invokeExact(states, slot);
            return slot;
        }
    }

    /** What {@link #planes} said of each state, until what the game says may have changed ({@link #again}). Read and written under the maps' lock. */
    private static final IdentityHashMap<Object, Integer> KNOWN = new IdentityHashMap<Object, Integer>();

    /** Whether path hazards were answered when these were asked: until they are, and once they no longer are, every block counts as one. */
    private static boolean hazardsKnown;

    private static int known(Object state) throws Throwable {
        if (hazardsKnown != Around.PATH.on()) { KNOWN.clear(); hazardsKnown = !hazardsKnown; }
        Integer had = KNOWN.get(state);
        if (had != null) return had;
        int is = planes(state);
        if (Around.looks != null) KNOWN.put(state, is);
        return is;
    }

    private static final Shadow FILLS = Shadow.of("entity-tick.block-maps");

    /** A section's blocks on their way to Blood: the game's packed words, the number each cell gets, which id a number is, and what that is. */
    private static final class Fill {
        static final ByteBuffer RAW = Moves.room(4096 * 8), IDS = Moves.room(4096 * 2), ORDER = Moves.room(4096 * 4), PLANES = Moves.room(4096 * 4), NONE = Moves.room(4096 * 2);
        static final LongBuffer WORDS = RAW.asLongBuffer();
        static final long RAWA = Native.address(RAW), IDSA = Native.address(IDS), ORDERA = Native.address(ORDER), PLANESA = Native.address(PLANES), NONEA = Native.address(NONE);
        static ByteBuffer seen = Moves.room(4096 * 4);
        static long seenAt = Native.address(seen);
    }

    /** Whether Blood wrote the section's map from the game's own packed words; what each of its few kinds of block is, is asked here. */
    private static boolean packed(Object states, int slot) throws Throwable {
        Object data = (Object) Ops.DATA.invokeExact(states), storage = (Object) Ops.STORAGE.invokeExact(data), palette = (Object) Ops.PALETTE.invokeExact(data);
        long maps = (long) SLOTS * WORDS;
        if (storage.getClass() == Ops.ONE_KIND) {
            Fill.PLANES.putInt(0, known((Object) Ops.VALUE.invokeExact(palette, 0)));
            return CollideNative.fill(Maps.ADDRESS, maps, slot, Fill.NONEA, 4096, Fill.PLANESA, 1) == 1;
        }
        if (storage.getClass() != Ops.PACKED) return false;
        int width = (int) Ops.BITS.invokeExact(storage);
        long[] raw = (long[]) Ops.RAW.invokeExact(storage);
        if (width < 1 || width > 24 || raw.length > 4096) return false;
        if (4 << width > Fill.seen.capacity()) {
            Fill.seen = Moves.room(4 << width);
            Fill.seenAt = Native.address(Fill.seen);
        }
        Fill.WORDS.clear();
        Fill.WORDS.put(raw);
        int n = (int) PackNative.number(Fill.RAWA, raw.length, width, 4096, Fill.seenAt, Fill.seen.capacity() / 4, Fill.ORDERA, 4096, Fill.IDSA, 4096);
        for (int i = 0; i < n; i++) Fill.PLANES.putInt(i * 4, known((Object) Ops.VALUE.invokeExact(palette, Fill.ORDER.getInt(i * 4))));
        return n > 0 && CollideNative.fill(Maps.ADDRESS, maps, slot, Fill.IDSA, 4096, Fill.PLANESA, n) == 1;
    }

    /** What the map says of a cell, as {@link #planes} says it. */
    private static int mapped(int slot, int cell) {
        int at = (slot - 1) * WORDS + (cell >> 6), is = (Maps.BYTES.get(((slot - 1) * WORDS + KINDS) * 8 + cell) & 255) << 8;
        for (int p = 0; p < 7; p++) is |= (int) (Maps.AT.get(at + p * 64) >>> cell & 1) << p;
        return is | (int) (Maps.AT.get(at + ACTS) >>> cell & 1) << 16;
    }

    private static void fill(Object states, int slot) throws Throwable {
        boolean done = false;
        if (!FILLS.disabled()) {
            boolean check = FILLS.sample(), hazards = Around.PATH.on();
            done = packed(states, slot);
            if (!done) FILLS.fallback();
            else if (check && hazards == Around.PATH.on()) {
                for (int i = 0; i < 4096 && done; i++) {
                    Object s = (Object) Ops.AT.invokeExact(states, i);
                    if (mapped(slot, i) == planes(s)) continue;
                    FILLS.mismatch("cell " + i + " is " + s + ", mapped as " + mapped(slot, i));
                    done = false;
                }
                FILLS.verified();
            }
        }
        if (!done) for (int i = 0; i < 4096; i++) put(slot, i, known((Object) Ops.AT.invokeExact(states, i)));
        CHANGED[slot]++;
    }

    /** Fills every map again: what the game says of a block may have changed. */
    static void again() {
        if (!ready) return;
        try {
            synchronized (Maps.class) {
                KNOWN.clear();
                for (Map.Entry<Reference<?>, Integer> h : Maps.HELD.entrySet()) {
                    Object states = h.getKey().get();
                    if (states != null && (int) Ops.SLOT.invokeExact(states) == h.getValue()) fill(states, h.getValue());
                }
            }
        } catch (Throwable t) { SHADOW.unsupported("filling the maps again: " + t); }
    }

    /** Called by the container after every block it stores. */
    public static void stored(int slot, int cell, Object state) { if (slot != 0) wrote(slot, cell, state); }

    private static void wrote(int slot, int cell, Object state) {
        try { synchronized (Maps.class) { if (put(slot, cell, known(state))) CHANGED[slot]++; } }
        catch (Throwable t) { SHADOW.unsupported("a block write: " + t); }
    }

    // ---- the query ----

    private static final int NEW = 0, BLOOD = 1, STOCK = 2;

    /** Stands in for the {@code cursor.advance()} of BlockCollisions.computeNext. */
    public static boolean advance(Object self, Object cursor) {
        if (!ready) return stockAdvance(self, cursor);
        try {
            int state = (int) Ops.STATE.invokeExact(self);
            if (state == NEW) {
                state = SHADOW.disabled() ? STOCK : start(self, cursor);
                Ops.SET_STATE.invokeExact(self, state);
            }
            if (state == STOCK) return (boolean) Ops.ADVANCE.invokeExact(cursor);
            long m = (long) Ops.M0.invokeExact(self);
            int bit;
            if (m != 0) {
                bit = Long.numberOfTrailingZeros(m);
                Ops.SET_M0.invokeExact(self, m & m - 1);
            } else {
                m = (long) Ops.M1.invokeExact(self);
                if (m == 0) return false;
                bit = 64 + Long.numberOfTrailingZeros(m);
                Ops.SET_M1.invokeExact(self, m & m - 1);
            }
            Ops.INDEX.invokeExact(cursor, bit);
            return (boolean) Ops.ADVANCE.invokeExact(cursor);
        } catch (RuntimeException e) { throw e; } catch (Error e) { throw e; } catch (Throwable t) { throw new IllegalStateException(t); }
    }

    private static final ClassValue<MethodHandle> PLAIN = new ClassValue<MethodHandle>() {
        @Override protected MethodHandle computeValue(Class<?> c) {
            try { return Ops0.advance(c); } catch (Exception e) { throw new IllegalStateException(e); }
        }
    };

    private static final class Ops0 {
        static MethodHandle advance(Class<?> c) throws Exception {
            return MethodHandles.publicLookup().unreflect(c.getMethod("advance")).asType(MethodType.methodType(boolean.class, Object.class));
        }
    }

    /** Whether the maps can be used; the first call decides. {@code c} is the game's BlockCollisions. */
    static boolean start(Class<?> c) {
        if (!ready && refused == null) synchronized (Collide.class) {
            if (!ready && refused == null) {
                for (String n : NEEDED) {
                    try { Class.forName(n, false, c.getClassLoader()); } catch (ClassNotFoundException e) { }
                    if (!PROVED.contains(n.substring(n.lastIndexOf('.') + 1))) refuse(n + " was not proved");
                }
                if (refused == null) try {
                    game = c;
                    if (Ops.PISTON == null || Maps.ADDRESS == 0) refuse("no maps"); else ready = true;
                } catch (Throwable t) { refuse("the game's members: " + (t.getCause() != null ? t.getCause() : t)); }
            }
        }
        return ready && !SHADOW.disabled();
    }

    /** Whether this thread is the one that builds and reads the maps; the first to ask, unless that one ended. */
    static boolean mine() {
        Thread me = Thread.currentThread(), o = owner;
        if (o == me) return true;
        if (o != null && o.isAlive()) return false;
        owner = me;
        return true;
    }

    static long maps() { return Maps.ADDRESS; }

    /** The map of a section that has none yet; 0 when all are taken. */
    static int build(Object states) { try { return slot(states); } catch (Throwable t) { return 0; } }

    private static boolean stockAdvance(Object self, Object cursor) {
        start(self.getClass());
        try { return ready ? advance(self, cursor) : (boolean) PLAIN.get(cursor.getClass()).invokeExact(cursor); }
        catch (RuntimeException e) { throw e; } catch (Error e) { throw e; } catch (Throwable t) { throw new IllegalStateException(t); }
    }

    private static int stock() { SHADOW.fallback(); return STOCK; }

    private static int start(Object self, Object cursor) throws Throwable {
        Thread me = Thread.currentThread();
        if (owner != me) {
            Object world = (Object) Ops.WORLD.invokeExact(self);
            if (world.getClass() == Ops.REGION || owner != null && owner.isAlive()) return stock();
            owner = me;
        }
        int x = (int) Ops.X.invokeExact(cursor), y = (int) Ops.Y.invokeExact(cursor), z = (int) Ops.Z.invokeExact(cursor);
        int w = (int) Ops.W.invokeExact(cursor), h = (int) Ops.H.invokeExact(cursor), d = (int) Ops.D.invokeExact(cursor);
        if (w < 2 || h < 2 || d < 2 || w > 16 || h > 16 || d > 16 || w * h * d > 128) return stock();
        ByteBuffer q = Maps.Q;
        q.putInt(0, x).putInt(4, y).putInt(8, z).putInt(12, w).putInt(16, h).putInt(20, d);
        int cx = x >> 4, cy = y >> 4, cz = z >> 4, nx = (x + w - 1 >> 4) - cx, ny = (y + h - 1 >> 4) - cy, nz = (z + d - 1 >> 4) - cz;
        for (int k = 0; k < 2; k++) for (int i = 0; i < 2; i++) {
            Object[] sections = null;
            int low = 0;
            if (k <= nz && i <= nx) {
                Object chunk = (Object) Ops.CHUNK.invokeExact(self, (cx + i) << 4, (cz + k) << 4);
                if (chunk != null) { // the game skips every block of a chunk that is not loaded
                    Class<?> c = chunk.getClass();
                    if (c == Ops.FULL) { if ((boolean) Ops.DEBUG.invokeExact((Object) Ops.LEVEL.invokeExact(chunk))) return stock(); }
                    else if (c != Ops.PROTO) return stock();
                    sections = (Object[]) Ops.SECTIONS.invokeExact(chunk);
                    low = (int) Ops.MIN_Y.invokeExact(chunk) >> 4;
                }
            }
            for (int j = 0; j < 2; j++) {
                int slot = 0, s = cy + j - low;
                if (sections != null && j <= ny && s >= 0 && s < sections.length && !(boolean) Ops.ONLY_AIR.invokeExact(sections[s])) {
                    slot = slot((Object) Ops.STATES.invokeExact(sections[s]));
                    if (slot == 0) return stock();
                }
                q.putInt((6 + j * 4 + k * 2 + i) * 4, slot);
            }
        }
        Maps.OUT.putLong(0, 0).putLong(8, 0);
        if (CollideNative.blocks(Maps.ADDRESS, (long) SLOTS * WORDS, Maps.QA, 14, Maps.OA, 2) == 0) return stock();
        long m0 = Maps.OUT.getLong(0), m1 = Maps.OUT.getLong(8);
        if (!hooksLeaveAirAlone(self, x, y, z, w, h, d, m0, m1)) return stock();
        if (SHADOW.sample()) {
            long[] live = live(self, x, y, z, w, h, d);
            SHADOW.verified();
            if (live[0] != m0 || live[1] != m1) {
                SHADOW.mismatch("box at " + x + " " + y + " " + z + " size " + w + "x" + h + "x" + d + ": Blood " + Long.toHexString(m0) + "," + Long.toHexString(m1) + ", the world " + Long.toHexString(live[0]) + "," + Long.toHexString(live[1]));
                return STOCK;
            }
        }
        Ops.SET_M0.invokeExact(self, m0);
        Ops.SET_M1.invokeExact(self, m1);
        return BLOOD;
    }

    /** Asks the game, with this query's own entity, for the shape of one skipped block inside the box: a mod that makes air solid for it keeps the query stock. */
    private static boolean hooksLeaveAirAlone(Object self, int x, int y, int z, int w, int h, int d, long m0, long m1) throws Throwable {
        for (int k = 1; k < d - 1; k++) for (int j = h - 2; j > 0; j--) for (int i = 1; i < w - 1; i++) {
            int bit = (k * h + j) * w + i;
            if (((bit < 64 ? m0 : m1) >> bit & 1) != 0) continue;
            Object chunk = (Object) Ops.CHUNK.invokeExact(self, x + i, z + k);
            if (chunk == null) continue;
            Object pos = (Object) Ops.POS.invokeExact(self);
            Object ignored = (Object) Ops.SET_POS.invokeExact(pos, x + i, y + j, z + k);
            Object state = (Object) Ops.BLOCK_STATE.invokeExact(chunk, pos);
            return (boolean) Ops.EMPTY.invokeExact((Object) Ops.SHAPE.invokeExact(state, (Object) Ops.WORLD.invokeExact(self), pos, (Object) Ops.CONTEXT.invokeExact(self)));
        }
        return true;
    }

    /** The same answer read block by block from the world. */
    private static long[] live(Object self, int x, int y, int z, int w, int h, int d) throws Throwable {
        long[] out = new long[2];
        Object pos = (Object) Ops.POS.invokeExact(self);
        for (int k = 0, bit = 0; k < d; k++) for (int j = 0; j < h; j++) for (int i = 0; i < w; i++, bit++) {
            int type = (i == 0 || i == w - 1 ? 1 : 0) + (j == 0 || j == h - 1 ? 1 : 0) + (k == 0 || k == d - 1 ? 1 : 0);
            if (type == 3) continue;
            Object chunk = (Object) Ops.CHUNK.invokeExact(self, x + i, z + k);
            if (chunk == null) continue;
            Object ignored = (Object) Ops.SET_POS.invokeExact(pos, x + i, y + j, z + k);
            if ((planes((Object) Ops.BLOCK_STATE.invokeExact(chunk, pos)) >> type & 1) != 0) out[bit >> 6] |= 1L << bit;
        }
        return out;
    }
}
