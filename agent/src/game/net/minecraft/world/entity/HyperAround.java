// What an entity asks about the blocks around it, answered from Blood's maps of the sections: is it in a fluid, in fire, in a wall, in a block that
// does something to it, does a block beside a path's step worry it. Only "nothing there" is answered here; where something is, the game's own code
// runs. One look in Blood holds for all of an entity's questions until it leaves the blocks looked at or one of them changes.
package net.minecraft.world.entity;

import java.nio.ByteBuffer;
import java.util.function.Predicate;
import mchyper.bridge.*;
import net.minecraft.core.BlockPos;
import net.minecraft.world.level.*;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.level.material.FluidState;
import net.minecraft.world.level.pathfinder.*;
import net.minecraft.world.phys.AABB;

public final class HyperAround implements Around.Looks {
    private static final int HAZARD = 6;
    private static final ByteBuffer OUT = Moves.room(48);
    private static final long OUTA = Moves.address(OUT);
    /** The 3 x 3 x 3 blocks around a step but the column it is in, x then y then z: {@code checkNeighbourBlocks} leaves those out. */
    private static final long RING;
    private static boolean filled;
    static {
        long r = 0;
        for (int z = 0, bit = 0; z < 3; z++) for (int y = 0; y < 3; y++) for (int x = 0; x < 3; x++, bit++) if (x != 1 || z != 1) r |= 1L << bit;
        RING = r;
    }

    /** Run by the patched Entity's class initialiser. */
    static void start() { Around.looks = new HyperAround(); }

    // ---- what a block is ----

    /** A level of one block, for the game's own question about it. */
    private static final class One implements BlockGetter {
        BlockState state;
        @Override public BlockState getBlockState(BlockPos p) { return state; }
        @Override public FluidState getFluidState(BlockPos p) { return state.getFluidState(); }
        @Override public net.minecraft.world.level.block.entity.BlockEntity getBlockEntity(BlockPos p) { return null; }
        @Override public int getHeight() { return 384; }
        @Override public int getMinBuildHeight() { return -64; }
    }

    /** Whether a class of block leaves what it means to a path to NeoForge's defaults, which look at nothing but the block. */
    private static final ClassValue<Boolean> USUAL = new ClassValue<Boolean>() {
        @Override protected Boolean computeValue(Class<?> c) {
            try {
                Class<?>[] at = { BlockState.class, BlockGetter.class, BlockPos.class, Mob.class, PathType.class };
                return own(c, "getAdjacentBlockPathType", at) && own(c, "getBlockPathType", java.util.Arrays.copyOf(at, 4)) && own(c, "isBurning", java.util.Arrays.copyOf(at, 3));
            } catch (Throwable t) { return false; }
        }
        private boolean own(Class<?> c, String name, Class<?>[] args) throws Exception { return c.getMethod(name, args).getDeclaringClass().getName().equals("net.neoforged.neoforge.common.extensions.IBlockExtension"); }
    };

    @Override public boolean fluid(Object state) { return !((BlockState) state).getFluidState().isEmpty(); }

    @Override public boolean hazard(Object o) {
        BlockState s = (BlockState) o;
        if (!Around.PATH.on() || !s.getFluidState().isEmpty() || !USUAL.get(s.getBlock().getClass())) return true;
        try {
            One l = new One();
            l.state = s;
            BlockPos p = new BlockPos(0, 0, 0);
            PathType t = WalkNodeEvaluator.mchyper$open$getPathTypeFromState(l, p);
            return t == PathType.DAMAGE_OTHER || t == PathType.DAMAGE_FIRE || t == PathType.LAVA || t == PathType.WATER || t == PathType.DAMAGE_CAUTIOUS || s.getAdjacentBlockPathType(l, p, null, t) != null;
        } catch (RuntimeException needsMore) { return true; }
    }

    /** Whether a class leaves this method to the one the game has it from. */
    private static boolean leaves(Class<?> c, String to, String name, Class<?>... args) {
        try {
            for (; c != null; c = c.getSuperclass()) for (java.lang.reflect.Method m : c.getDeclaredMethods()) if (m.getName().equals(name) && java.util.Arrays.equals(m.getParameterTypes(), args)) return c.getName().equals(to);
        } catch (Throwable t) { }
        return false;
    }

    /** Whether this class of block does nothing to a body inside it: {@code entityInside} is the game's empty default. */
    private static final ClassValue<Boolean> IDLE = new ClassValue<Boolean>() {
        @Override protected Boolean computeValue(Class<?> c) { return leaves(c, "net.minecraft.world.level.block.state.BlockBehaviour", "entityInside", BlockState.class, Level.class, BlockPos.class, Entity.class); }
    };
    /** Whether this class of entity does nothing of its own in {@code onInsideBlock}. */
    private static final ClassValue<Boolean> CALM = new ClassValue<Boolean>() {
        @Override protected Boolean computeValue(Class<?> c) { return leaves(c, "net.minecraft.world.entity.Entity", "onInsideBlock", BlockState.class); }
    };

    @Override public boolean acts(Object o) {
        BlockState s = (BlockState) o;
        return !s.getFluidState().isEmpty() || !IDLE.get(s.getBlock().getClass()) || s.is(net.minecraft.tags.BlockTags.FIRE) || s.is(Blocks.LAVA);
    }

    // ---- what a block is to a path search ----

    /** Set by the first path search: the maps made before it know no kinds. */
    private static boolean kinds;
    private static final java.util.IdentityHashMap<Object, Integer> KIND_OF = new java.util.IdentityHashMap<>();
    private static final java.util.HashMap<String, Integer> KINDS = new java.util.HashMap<>();
    /** Three numbers a kind: its path type, the type it gives a step beside it or -1, whether it is water. And how high it stands. */
    public static final ByteBuffer TYPES = Moves.room(256 * 12), TOPS = Moves.room(256 * 8);
    /** What each kind is to flowing water ({@link Spreads.Water}); 0, ask the game, until the first block of water spreads. */
    public static final ByteBuffer WATERS = Moves.room(256 * 4);
    public static final long WATERSA = Moves.address(WATERS);
    public static final long TYPESA = Moves.address(TYPES), TOPSA = Moves.address(TOPS);

    /** Whether a kind of fluid answers for paths as NeoForge's own do, by nothing but the block. */
    private static final ClassValue<Boolean> PLAIN_FLUID = new ClassValue<Boolean>() {
        @Override protected Boolean computeValue(Class<?> c) {
            try {
                for (Class<?> k = c; k != Object.class; k = k.getSuperclass()) if (!k.getName().startsWith("net.neoforged."))
                    for (java.lang.reflect.Method m : k.getDeclaredMethods()) if (m.getName().endsWith("BlockPathType")) return false;
                return true;
            } catch (Throwable t) { return false; }
        }
    };

    /** Fills in the kinds of every map there is; the first path search calls this. */
    public static void learnKinds() { if (!kinds) { kinds = true; Around.tagsChanged(); } }

    /** Fills in the kinds again, now with what they are to water. */
    public static void learnWater() { kinds = true; Around.tagsChanged(); }

    private static int water(BlockState s) { Spreads.Water w = Spreads.water; return w == null ? Spreads.ASK : w.of(s); }

    /** Whether the game, asked for this mover, still has air stop nothing and stone stop everything, and it stands on no liquid. */
    public static boolean plain(Mob m) {
        if (!HyperMove.SINKS.get(m.getClass())) return false;
        if (!Moves.asks) return true;
        net.minecraft.world.phys.shapes.CollisionContext who = net.minecraft.world.phys.shapes.CollisionContext.of(m);
        BlockPos p = m.blockPosition();
        return Blocks.STONE.defaultBlockState().getCollisionShape(m.level(), p, who) == net.minecraft.world.phys.shapes.Shapes.block() && Blocks.AIR.defaultBlockState().getCollisionShape(m.level(), p, who).isEmpty();
    }

    @Override public void forget() { synchronized (KINDS) { KIND_OF.clear(); KINDS.clear(); } }

    @Override public int kind(Object state) {
        if (!kinds) return 255;
        synchronized (KINDS) {
            Integer k = KIND_OF.get(state);
            if (k == null) KIND_OF.put(state, k = learn((BlockState) state));
            return k;
        }
    }

    /** Blocks whose shape changes with who looks at them and with nothing else: a path's floors are looked at by nobody. */
    private static final java.util.List<String> SEEN_BY = java.util.Arrays.asList("net.minecraft.world.level.block.PowderSnowBlock", "net.minecraft.world.level.block.ScaffoldingBlock");

    private static int learn(BlockState s) {
        try {
            if (KINDS.isEmpty()) add(PathType.OPEN.ordinal(), -1, false, 0, water(Blocks.AIR.defaultBlockState())); // kind 0 is what a section of only air is made of
            FluidState f = s.getFluidState();
            if (!USUAL.get(s.getBlock().getClass()) || !f.isEmpty() && !PLAIN_FLUID.get(f.getFluidType().getClass()) || s.getBlock().hasDynamicShape() && !SEEN_BY.contains(s.getBlock().getClass().getName())) return 255;
            One l = new One();
            l.state = s;
            BlockPos p = new BlockPos(0, 0, 0);
            PathType t = WalkNodeEvaluator.mchyper$open$getPathTypeFromState(l, p), by = s.getAdjacentBlockPathType(l, p, null, t);
            if (by == null) by = f.getAdjacentBlockPathType(l, p, null, t);
            if (by == null) by = t == PathType.DAMAGE_OTHER ? PathType.DANGER_OTHER : t == PathType.DAMAGE_FIRE || t == PathType.LAVA ? PathType.DANGER_FIRE : t == PathType.WATER ? PathType.WATER_BORDER : t == PathType.DAMAGE_CAUTIOUS ? t : null;
            net.minecraft.world.phys.shapes.VoxelShape shape = s.getCollisionShape(l, p);
            return add(t.ordinal(), by == null ? -1 : by.ordinal(), f.is(net.minecraft.tags.FluidTags.WATER), shape.isEmpty() ? 0 : shape.max(net.minecraft.core.Direction.Axis.Y), water(s));
        } catch (RuntimeException needsMore) { return 255; }
    }

    private static int add(int type, int beside, boolean water, double top, int flow) {
        String key = type + " " + beside + " " + water + " " + top + " " + flow;
        Integer have = KINDS.get(key);
        if (have != null) return have;
        int k = KINDS.size();
        if (k >= 255) return 255;
        TYPES.putInt(k * 12, type).putInt(k * 12 + 4, beside).putInt(k * 12 + 8, water ? 1 : 0);
        TOPS.putDouble(k * 8, top);
        WATERS.putInt(k * 4, flow);
        KINDS.put(key, k);
        return k;
    }

    // ---- the questions ----

    /** The bits of the box's blocks in a plane, the first 64 in OUT; -1 when the game must look. */
    private static long in(int plane, CollisionGetter l, int ax, int ay, int az, int bx, int by, int bz) {
        int w = bx - ax + 1, h = by - ay + 1, d = bz - az + 1;
        if (w < 1 || h < 1 || d < 1 || w > 16 || h > 16 || d > 16 || w * h * d > 128 || !HyperMove.blocks(l, ax, ay, az, bx, by, bz)) return -1;
        for (int k = 0; k <= (bz >> 4) - (az >> 4); k++) for (int i = 0; i <= (bx >> 4) - (ax >> 4); i++) if (HyperMove.CHUNKS[k * 2 + i] == null) return -1;
        OUT.putLong(0, 0).putLong(8, 0);
        return AroundNative.inPlane(Moves.maps(), Moves.mapWords(), HyperMove.ATA, 11, plane, ax, ay, az, w, h, d, OUTA, 2) - 1;
    }

    /** The chunks of the box last touched, by z, x from its lowest. */
    private static final LevelChunk[] TOUCHED = new LevelChunk[4];
    /** In which order a question goes through its box: x, then y, then z as loops do; the same from the far corner back; z outermost and x innermost, as a stream of blocks does. */
    private static final int LOOP = 0, BACK = 1, STREAM = 2;

    /**
     * Asks the level for the box's chunks as the game's look at all its blocks does. That is more than a look: the server marks a chunk as used
     * this tick, and the marks decide the order chunks are worked through; so they are asked for in the order the game comes to them. It keeps the
     * last four at hand: going back and forth between two, the second can push out the first once, and after two rounds nothing more happens.
     * Only for a question answered here: the game's own look does it itself.
     */
    private static void touch(Level l, int order, int ax, int ay, int az, int bx, int by, int bz) {
        int x = ax >> 4, z = az >> 4, nx = (bx >> 4) - x, nz = (bz >> 4) - z;
        if (nx + nz == 0) { TOUCHED[0] = l.getChunk(x, z); return; }
        boolean turned = order == STREAM; // the outer way is z
        int outer = turned ? nz : nx, inner = turned ? nx : nz, a = turned ? az : ax, b = turned ? bz : bx;
        for (int i = 0; i <= outer; i++) {
            int u = order == BACK ? outer - i : i;
            int rows = order == BACK ? outer == 0 || i == 0 ? 2 : 1 : ((u < outer ? a | 15 : b) - (u > 0 ? b & ~15 : a) + 1) * (by - ay + 1);
            for (int n = inner == 0 ? 1 : Math.min(rows, 2); n > 0; n--) for (int k = 0; k <= inner; k++) {
                int v = order == BACK ? inner - k : k, cx = turned ? v : u, cz = turned ? u : v;
                TOUCHED[cz * 2 + cx] = l.getChunk(x + cx, z + cz);
            }
        }
    }

    private static int ceil(double v) { int i = (int) v; return v > i ? i + 1 : i; }

    // ---- one look ----

    /** What Blood saw around one entity: for up to 128 blocks, x then y then z, which are not air, hold a fluid, act on a body inside. */
    private static final class Look {
        int x, y, z, w, h, d, n, sx, sz;
        long air0, air1, fluid0, fluid1, act0, act1;
        boolean whole;
        final LevelChunk[] chunks = new LevelChunk[4];
        final LevelChunkSection[] sections = new LevelChunkSection[8];
        final int[] slots = new int[8], changed = new int[8];

        /** Whether it covers the box from a to b and none of its blocks has changed. */
        boolean holds(int ax, int ay, int az, int bx, int by, int bz) {
            if (!whole || ax < x || ay < y || az < z || bx >= x + w || by >= y + h || bz >= z + d) return false;
            for (int i = 0; i < n; i++) {
                int slot = slots[i];
                if (slot == 0 ? !sections[i].hasOnlyAir() : Moves.changed[slot] != changed[i]) return false; // a map is one section's until that is gone, and counts as changed when another gets it
            }
            return true;
        }

        /** Whether it saw the chunks just touched for this box: not one that was let go and loaded again since. */
        boolean same(int ax, int az, int bx, int bz) {
            for (int k = az >> 4; k <= bz >> 4; k++) for (int i = ax >> 4; i <= bx >> 4; i++) if (chunks[(k - sz) * 2 + i - sx] != TOUCHED[(k - (az >> 4)) * 2 + i - (ax >> 4)]) return whole = false;
            return true;
        }

        /** The first of the box's marked blocks after {@code bit}, x then y then z, put in {@link #AT_BIT}; -1 when there is none left. */
        int next(long lo, long hi, int bit, int ax, int ay, int az, int bx, int by, int bz) {
            while (++bit < 128) {
                long rest = bit < 64 ? lo >>> bit : hi >>> bit;
                if (rest == 0) {
                    if (bit >= 64) return -1;
                    bit = 63;
                    continue;
                }
                bit += Long.numberOfTrailingZeros(rest);
                int i = x + bit % w, j = y + bit / w % h, m = z + bit / w / h;
                if (i >= ax && i <= bx && j >= ay && j <= by && m >= az && m <= bz) { AT_BIT.set(i, j, m); return bit; }
            }
            return -1;
        }

        BlockState state(BlockPos p) { return chunks[((p.getZ() >> 4) - sz) * 2 + (p.getX() >> 4) - sx].getBlockState(p); }

        boolean any(long lo, long hi, int ax, int ay, int az, int bx, int by, int bz) {
            if ((lo | hi) == 0) return false;
            int len = bx - ax + 1;
            for (int k = az; k <= bz; k++) for (int j = ay; j <= by; j++) {
                int bit = ((k - z) * h + j - y) * w + ax - x;
                long row = bit >= 64 ? hi >>> bit : bit + len > 64 ? lo >>> bit | hi << -bit : lo >>> bit;
                if ((row & (1L << len) - 1) != 0) return true;
            }
            return false;
        }
    }

    private static final BlockPos.MutableBlockPos AT_BIT = new BlockPos.MutableBlockPos();
    private static final ByteBuffer AT = Moves.room(44);
    private static final long ATA = Moves.address(AT);

    /**
     * The entity's look, if it covers the box from a to b and still is what is there, else a new one of its body and a block around; null when the
     * game must look. It takes its chunks from where the light engine does, which marks nothing.
     */
    private static Look look(Entity e, Level l, int ax, int ay, int az, int bx, int by, int bz) {
        Look k = (Look) e.mchyper$look;
        if (k != null && k.holds(ax, ay, az, bx, by, bz)) return k;
        AABB b = e.getBoundingBox();
        int low = l.getMinBuildHeight(), x = Math.min(ax, HyperMove.floor(b.minX) - 1), y = Math.min(ay, HyperMove.floor(b.minY) - 1), z = Math.min(az, HyperMove.floor(b.minZ) - 1),
            w = Math.max(bx, HyperMove.floor(b.maxX) + 1) + 1 - x, h = Math.max(by, HyperMove.floor(b.maxY) + 1) + 1 - y, d = Math.max(bz, HyperMove.floor(b.maxZ) + 1) + 1 - z;
        if (ax > bx || ay > by || az > bz || ay < low || by >= low + l.getHeight()) return null; // the game looks no chunk up for a block out of the level
        if (w > 16 || h > 16 || d > 16 || w * h * d > 128) { // too big to look further than was asked
            x = ax; y = ay; z = az; w = bx + 1 - x; h = by + 1 - y; d = bz + 1 - z;
            if (w > 16 || h > 16 || d > 16 || w * h * d > 128) return null;
        }
        if (k == null) e.mchyper$look = k = new Look();
        k.whole = false;
        k.n = 0;
        k.sx = x >> 4;
        k.sz = z >> 4;
        for (int i = 3; i < 11; i++) AT.putInt(i * 4, 0);
        AT.putInt(0, k.sx).putInt(4, y >> 4).putInt(8, k.sz);
        for (int q = 0; q < 4; q++) {
            k.chunks[q] = null;
            if ((q & 1) > (x + w - 1 >> 4) - k.sx || q >> 1 > (z + d - 1 >> 4) - k.sz) continue;
            Object at = l.getChunkSource().getChunkForLighting(k.sx + (q & 1), k.sz + (q >> 1));
            if (at instanceof ImposterProtoChunk) at = ((ImposterProtoChunk) at).getWrapped(); // a finished chunk behind the unfinished one it was
            if (!(at instanceof LevelChunk)) return null;
            LevelChunk c = k.chunks[q] = (LevelChunk) at;
            LevelChunkSection[] all = c.getSections();
            for (int s = y >> 4, i = 0; s <= y + h - 1 >> 4; s++, i++) {
                int in = s - (c.getMinBuildHeight() >> 4), slot = 0;
                if (in < 0 || in >= all.length) continue;
                if (!all[in].hasOnlyAir()) {
                    PalettedContainer<?> p = all[in].getStates();
                    slot = p.mchyper$slot;
                    if (slot == 0 && (slot = Moves.build(p)) == 0) return null;
                }
                AT.putInt((3 + i * 4 + q) * 4, slot);
                k.sections[k.n] = all[in];
                k.slots[k.n] = slot;
                k.changed[k.n++] = Moves.changed[slot];
            }
        }
        for (int i = 0; i < 6; i++) OUT.putLong(i * 8, 0);
        if (AroundNative.look(Moves.maps(), Moves.mapWords(), ATA, 11, x, y, z, w, h, d, OUTA, 6) != 1) return null;
        k.x = x; k.y = y; k.z = z; k.w = w; k.h = h; k.d = d;
        k.air0 = OUT.getLong(0); k.air1 = OUT.getLong(8); k.fluid0 = OUT.getLong(16); k.fluid1 = OUT.getLong(24); k.act0 = OUT.getLong(32); k.act1 = OUT.getLong(40);
        k.whole = true;
        return k;
    }

    // ---- the questions a look answers ----

    /** Whether the blocks from a to b hold no fluid. */
    private static boolean noFluid(Entity e, Level l, int order, int ax, int ay, int az, int bx, int by, int bz) {
        Look k = look(e, l, ax, ay, az, bx, by, bz);
        if (k == null || k.any(k.fluid0, k.fluid1, ax, ay, az, bx, by, bz)) { Around.FLUID.fallback(); return false; }
        touch(l, order, ax, ay, az, bx, by, bz);
        if (!k.same(ax, az, bx, bz)) return false;
        if (Around.FLUID.sample()) {
            for (int i = ax; i <= bx; i++) for (int j = ay; j <= by; j++) for (int m = az; m <= bz; m++) if (!there(ax, az, i, j, m).getFluidState().isEmpty()) {
                Around.FLUID.mismatch("a fluid at " + i + " " + j + " " + m + " was not seen");
                return false;
            }
            Around.FLUID.verified();
        }
        return true;
    }

    /** A block of the box last touched, which starts at ax, az. */
    private static BlockState there(int ax, int az, int x, int y, int z) { return TOUCHED[((z >> 4) - (az >> 4)) * 2 + (x >> 4) - (ax >> 4)].getBlockState(HyperMove.POS.set(x, y, z)); }

    private static boolean on(Around.Part p, Level l) { return !l.isClientSide && !l.isDebug() && p.on() && Moves.on(BlockCollisions.class); }

    /** Whether no block {@code updateFluidHeightAndDoFluidPushing} looks at holds a fluid: then it does nothing. */
    static boolean dry(Entity e) {
        Level l = e.level();
        if (!on(Around.FLUID, l)) return false;
        AABB b = e.getBoundingBox();
        double x = b.minX + 0.001, y = b.minY + 0.001, z = b.minZ + 0.001, x1 = b.maxX - 0.001, y1 = b.maxY - 0.001, z1 = b.maxZ - 0.001;
        if (x > x1 || y > y1 || z > z1) return false;
        if (e.touchingUnloadedChunk()) { Around.FLUID.fallback(); return false; }
        return noFluid(e, l, LOOP, HyperMove.floor(x), HyperMove.floor(y), HyperMove.floor(z), ceil(x1) - 1, ceil(y1) - 1, ceil(z1) - 1);
    }

    /** Whether a mod's search for a fluid to stand on, in the 2 x 2 x 2 blocks at the feet, finds none; it only searches for a living entity that does not rise. */
    static boolean noFloor(Entity e, net.minecraft.world.phys.Vec3 v) {
        Level l = e.level();
        if (!(e instanceof LivingEntity) || v.y > 0 || !on(Around.FLUID, l)) return false;
        BlockPos p = e.blockPosition();
        return noFluid(e, l, BACK, p.getX() - 1, p.getY() - 1, p.getZ() - 1, p.getX(), p.getY(), p.getZ());
    }

    /** Stands in for {@code level.getBlockStatesIfLoaded(box).noneMatch(test)}, where {@code test} is "burns". */
    static boolean noneMatch(Level l, AABB b, Predicate<BlockState> test, Entity e) {
        if (!on(Around.FIRE, l)) return l.getBlockStatesIfLoaded(b).noneMatch(test);
        int ax = HyperMove.floor(b.minX), ay = HyperMove.floor(b.minY), az = HyperMove.floor(b.minZ), bx = HyperMove.floor(b.maxX), by = HyperMove.floor(b.maxY), bz = HyperMove.floor(b.maxZ);
        Look k = l.hasChunksAt(ax, ay, az, bx, by, bz) ? look(e, l, ax, ay, az, bx, by, bz) : null;
        boolean ask = k == null;
        // what acts on a body is seldom fire: only those blocks are asked about, and where one burns the game looks for itself
        for (int at = -1; !ask && (at = k.next(k.act0, k.act1, at, ax, ay, az, bx, by, bz)) >= 0; ) ask = test.test(k.state(AT_BIT));
        if (ask) { Around.FIRE.fallback(); return l.getBlockStatesIfLoaded(b).noneMatch(test); }
        touch(l, STREAM, ax, ay, az, bx, by, bz);
        if (k.same(ax, az, bx, bz) && !Around.FIRE.sample()) return true;
        boolean want = l.getBlockStatesIfLoaded(b).noneMatch(test);
        Around.FIRE.verified();
        if (!want) Around.FIRE.mismatch("a burning block in the box at " + b.minX + " " + b.minY + " " + b.minZ + " was not seen");
        return want;
    }

    /** Whether none of the blocks from a to b, which {@code checkInsideBlocks} has found loaded, does anything to this entity inside it. */
    static boolean inert(Entity e, BlockPos a, BlockPos b) {
        Level l = e.level();
        if (!on(Around.INSIDE, l) || !CALM.get(e.getClass())) return false;
        int ax = a.getX(), ay = a.getY(), az = a.getZ(), bx = b.getX(), by = b.getY(), bz = b.getZ();
        if (ax > bx || az > bz || !e.isAlive()) return false;
        Look k = look(e, l, ax, ay, az, bx, by, bz);
        if (k == null || k.any(k.act0, k.act1, ax, ay, az, bx, by, bz)) { Around.INSIDE.fallback(); return false; }
        touch(l, LOOP, ax, ay, az, bx, by, bz);
        if (!k.same(ax, az, bx, bz)) return false;
        if (Around.INSIDE.sample()) {
            for (int i = ax; i <= bx; i++) for (int j = ay; j <= by; j++) for (int m = az; m <= bz; m++) if (Around.looks.acts(there(ax, az, i, j, m))) {
                Around.INSIDE.mismatch("a block that acts at " + i + " " + j + " " + m + " was not seen");
                return false;
            }
            Around.INSIDE.verified();
        }
        return true;
    }

    /** Stands in for {@code BlockPos.betweenClosedStream(box).anyMatch(test)}, where {@code test} is "stifles, and is in the box": never air. */
    static boolean anyMatch(AABB b, Predicate<BlockPos> test, Entity e) {
        Level l = e.level();
        if (!on(Around.WALL, l)) return BlockPos.betweenClosedStream(b).anyMatch(test);
        int ax = HyperMove.floor(b.minX), ay = HyperMove.floor(b.minY), az = HyperMove.floor(b.minZ), bx = HyperMove.floor(b.maxX), by = HyperMove.floor(b.maxY), bz = HyperMove.floor(b.maxZ);
        Look k = look(e, l, ax, ay, az, bx, by, bz);
        // the test looks its block up in the level, which marks the chunk: with two of them the order is the game's to keep
        boolean one = ax >> 4 == bx >> 4 && az >> 4 == bz >> 4;
        if (k == null || !one && k.any(k.air0, k.air1, ax, ay, az, bx, by, bz)) { Around.WALL.fallback(); return BlockPos.betweenClosedStream(b).anyMatch(test); }
        touch(l, STREAM, ax, ay, az, bx, by, bz);
        boolean same = k.same(ax, az, bx, bz), got = false;
        if (same && one) for (int at = -1; !got && (at = k.next(k.air0, k.air1, at, ax, ay, az, bx, by, bz)) >= 0; ) got = test.test(AT_BIT);
        if (same && !Around.WALL.sample()) return got;
        boolean want = BlockPos.betweenClosedStream(b).anyMatch(test);
        Around.WALL.verified();
        if (same && want != got) Around.WALL.mismatch("a wall at " + b.minX + " " + b.minY + " " + b.minZ + " was not seen");
        return want;
    }

    // ---- a path's step ----

    /** Asks the level for the box's one chunk as the game's look does; false, and nothing asked, for a box in two or out of the level's height. */
    private static boolean one(Level l, int ax, int ay, int az, int bx, int by, int bz) {
        int low = l.getMinBuildHeight();
        if (ax >> 4 != bx >> 4 || az >> 4 != bz >> 4 || ay < low || by >= low + l.getHeight()) return false;
        l.getChunk(ax >> 4, az >> 4);
        return true;
    }

    /** Whether no block beside this one would make {@code checkNeighbourBlocks} answer anything but what it was given. */
    public static boolean harmless(PathfindingContext c, int x, int y, int z, PathType given) {
        CollisionGetter l = c.level();
        if (!Around.PATH.on() || !Moves.on(BlockCollisions.class)) return false;
        if (!filled) { // maps made before the path code was loaded know no hazards
            filled = true;
            Around.tagsChanged();
        }
        // a path is mostly found over its own copy of the chunks, which marks nothing
        if (l instanceof Level && !one((Level) l, x - 1, y - 1, z - 1, x + 1, y + 1, z + 1)) { Around.PATH.fallback(); return false; }
        if (in(HAZARD, l, x - 1, y - 1, z - 1, x + 1, y + 1, z + 1) < 0 || (OUT.getLong(0) & RING) != 0 || ((LevelChunk) HyperMove.CHUNKS[0]).getLevel().isDebug()) { Around.PATH.fallback(); return false; }
        if (Around.PATH.sample()) {
            PathType want = WalkNodeEvaluator.mchyper$neighbours(c, x, y, z, given);
            Around.PATH.verified();
            if (want != given) { Around.PATH.mismatch("beside " + x + " " + y + " " + z + " the game finds " + want); return false; }
        }
        return true;
    }
}
