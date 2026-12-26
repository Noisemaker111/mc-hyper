// What an entity asks about the blocks around it, answered from Blood's maps of the sections: is it in a fluid, is it in fire, does a block beside
// a path's step worry it. Only "nothing there" is answered here; where something is, the game's own code runs, for fire on those blocks alone.
package net.minecraft.world.entity;

import java.nio.ByteBuffer;
import java.util.function.Predicate;
import mchyper.bridge.*;
import net.minecraft.core.BlockPos;
import net.minecraft.world.level.*;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.LevelChunk;
import net.minecraft.world.level.material.FluidState;
import net.minecraft.world.level.pathfinder.*;
import net.minecraft.world.phys.AABB;

public final class HyperAround implements Around.Looks {
    private static final int NOT_AIR = 0, FLUID = 5, HAZARD = 6;
    private static final ByteBuffer OUT = Moves.room(16);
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
            PathType t = WalkNodeEvaluator.getPathTypeFromState(l, p);
            return t == PathType.DAMAGE_OTHER || t == PathType.DAMAGE_FIRE || t == PathType.LAVA || t == PathType.WATER || t == PathType.DAMAGE_CAUTIOUS || s.getAdjacentBlockPathType(l, p, null, t) != null;
        } catch (RuntimeException needsMore) { return true; }
    }

    // ---- what a block is to a path search ----

    /** Set by the first path search: the maps made before it know no kinds. */
    private static boolean kinds;
    private static final java.util.IdentityHashMap<Object, Integer> KIND_OF = new java.util.IdentityHashMap<>();
    private static final java.util.HashMap<String, Integer> KINDS = new java.util.HashMap<>();
    /** Three numbers a kind: its path type, the type it gives a step beside it or -1, whether it is water. And how high it stands. */
    public static final ByteBuffer TYPES = Moves.room(256 * 12), TOPS = Moves.room(256 * 8);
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

    private static int learn(BlockState s) {
        try {
            if (KINDS.isEmpty()) add(PathType.OPEN.ordinal(), -1, false, 0); // kind 0 is what a section of only air is made of
            FluidState f = s.getFluidState();
            if (!USUAL.get(s.getBlock().getClass()) || !f.isEmpty() && !PLAIN_FLUID.get(f.getFluidType().getClass()) || s.getBlock().hasDynamicShape()) return 255;
            One l = new One();
            l.state = s;
            BlockPos p = new BlockPos(0, 0, 0);
            PathType t = WalkNodeEvaluator.getPathTypeFromState(l, p), by = s.getAdjacentBlockPathType(l, p, null, t);
            if (by == null) by = f.getAdjacentBlockPathType(l, p, null, t);
            if (by == null) by = t == PathType.DAMAGE_OTHER ? PathType.DANGER_OTHER : t == PathType.DAMAGE_FIRE || t == PathType.LAVA ? PathType.DANGER_FIRE : t == PathType.WATER ? PathType.WATER_BORDER : t == PathType.DAMAGE_CAUTIOUS ? t : null;
            net.minecraft.world.phys.shapes.VoxelShape shape = s.getCollisionShape(l, p);
            return add(t.ordinal(), by == null ? -1 : by.ordinal(), f.is(net.minecraft.tags.FluidTags.WATER), shape.isEmpty() ? 0 : shape.max(net.minecraft.core.Direction.Axis.Y));
        } catch (RuntimeException needsMore) { return 255; }
    }

    private static int add(int type, int beside, boolean water, double top) {
        String key = type + " " + beside + " " + water + " " + top;
        Integer have = KINDS.get(key);
        if (have != null) return have;
        int k = KINDS.size();
        if (k >= 255) return 255;
        TYPES.putInt(k * 12, type).putInt(k * 12 + 4, beside).putInt(k * 12 + 8, water ? 1 : 0);
        TOPS.putDouble(k * 8, top);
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

    /**
     * Asks the level for the box's chunk as the game's look at its first block does. That is more than a look: the server marks the chunk as used
     * this tick, and the marks decide the order chunks are worked through. False, and nothing asked, for a box in two chunks or out of the
     * level's height, where the game's own order of looking matters.
     */
    private static boolean touch(Level l, int ax, int ay, int az, int bx, int by, int bz) {
        int low = l.getMinBuildHeight();
        if (ax >> 4 != bx >> 4 || az >> 4 != bz >> 4 || ay > by || ay < low || by >= low + l.getHeight()) return false;
        l.getChunk(ax >> 4, az >> 4);
        return true;
    }

    private static BlockState state(int x, int y, int z) {
        HyperMove.POS.set(x, y, z);
        return HyperMove.CHUNKS[((z >> 4) - HyperMove.AT.getInt(8)) * 2 + (x >> 4) - HyperMove.AT.getInt(0)].getBlockState(HyperMove.POS);
    }

    private static int ceil(double v) { int i = (int) v; return v > i ? i + 1 : i; }

    /** Whether no block {@code updateFluidHeightAndDoFluidPushing} looks at holds a fluid: then it does nothing. */
    static boolean dry(Entity e) {
        Level l = e.level();
        if (l.isClientSide || l.isDebug() || !Around.FLUID.on() || !Moves.on(BlockCollisions.class)) return false;
        AABB b = e.getBoundingBox();
        double x = b.minX + 0.001, y = b.minY + 0.001, z = b.minZ + 0.001, x1 = b.maxX - 0.001, y1 = b.maxY - 0.001, z1 = b.maxZ - 0.001;
        if (x > x1 || y > y1 || z > z1) return false;
        int ax = HyperMove.floor(x), ay = HyperMove.floor(y), az = HyperMove.floor(z), bx = ceil(x1) - 1, by = ceil(y1) - 1, bz = ceil(z1) - 1;
        if (e.touchingUnloadedChunk() || !touch(l, ax, ay, az, bx, by, bz)) { Around.FLUID.fallback(); return false; }
        if (in(FLUID, l, ax, ay, az, bx, by, bz) != 0) { Around.FLUID.fallback(); return false; }
        if (Around.FLUID.sample()) {
            for (int i = ax; i <= bx; i++) for (int j = ay; j <= by; j++) for (int k = az; k <= bz; k++) if (!state(i, j, k).getFluidState().isEmpty()) {
                Around.FLUID.mismatch("a fluid at " + i + " " + j + " " + k + " is not in the map");
                return false;
            }
            Around.FLUID.verified();
        }
        return true;
    }

    /** Stands in for {@code level.getBlockStatesIfLoaded(box).noneMatch(test)}, where {@code test} never holds for air. */
    static boolean noneMatch(Level l, AABB b, Predicate<BlockState> test) {
        if (l.isClientSide || l.isDebug() || !Around.FIRE.on() || !Moves.on(BlockCollisions.class) || test.test(Blocks.AIR.defaultBlockState())) return l.getBlockStatesIfLoaded(b).noneMatch(test);
        int ax = HyperMove.floor(b.minX), ay = HyperMove.floor(b.minY), az = HyperMove.floor(b.minZ), bx = HyperMove.floor(b.maxX), by = HyperMove.floor(b.maxY), bz = HyperMove.floor(b.maxZ);
        long n = l.hasChunksAt(ax, ay, az, bx, by, bz) && touch(l, ax, ay, az, bx, by, bz) ? in(NOT_AIR, l, ax, ay, az, bx, by, bz) : -1;
        if (n < 0) { Around.FIRE.fallback(); return l.getBlockStatesIfLoaded(b).noneMatch(test); }
        boolean none = true;
        int w = bx - ax + 1, h = by - ay + 1;
        for (int i = 0; none && n > 0 && i < 2; i++) for (long m = OUT.getLong(i * 8); none && m != 0; m &= m - 1) {
            int bit = i * 64 + Long.numberOfTrailingZeros(m);
            none = !test.test(state(ax + bit % w, ay + bit / w % h, az + bit / w / h));
        }
        if (Around.FIRE.sample()) {
            boolean want = l.getBlockStatesIfLoaded(b).noneMatch(test);
            Around.FIRE.verified();
            if (want != none) Around.FIRE.mismatch("the box at " + b.minX + " " + b.minY + " " + b.minZ + ": Blood " + none + ", the game " + want);
            return want;
        }
        return none;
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
        if (l instanceof Level && !touch((Level) l, x - 1, y - 1, z - 1, x + 1, y + 1, z + 1)) { Around.PATH.fallback(); return false; }
        if (in(HAZARD, l, x - 1, y - 1, z - 1, x + 1, y + 1, z + 1) < 0 || (OUT.getLong(0) & RING) != 0 || ((LevelChunk) HyperMove.CHUNKS[0]).getLevel().isDebug()) { Around.PATH.fallback(); return false; }
        if (Around.PATH.sample()) {
            PathType want = WalkNodeEvaluator.mchyper$neighbours(c, x, y, z, given);
            Around.PATH.verified();
            if (want != given) { Around.PATH.mismatch("beside " + x + " " + y + " " + z + " the game finds " + want); return false; }
        }
        return true;
    }
}
