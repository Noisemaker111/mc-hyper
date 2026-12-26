// An entity's movement step and the block it stands on, one Blood call each (blood-dropin/movement.blood). The game's own code answers whenever a
// block other than a whole cube, the world border or an entity that can be bumped into is near.
package net.minecraft.world.entity;

import java.lang.invoke.*;
import java.nio.ByteBuffer;
import java.util.*;
import mchyper.bridge.*;
import net.minecraft.core.BlockPos;
import net.minecraft.world.level.*;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.level.material.FluidState;
import net.minecraft.world.phys.*;
import net.minecraft.world.phys.shapes.*;

public final class HyperMove implements Moves.Solids {
    private static final MethodHandles.Lookup LOOKUP = MethodHandles.lookup();
    /** The entities of one level that others may bump into (boats, shulkers), and how many sections hold each. */
    private static final class Near extends IdentityHashMap<Entity, Integer> { }

    /** Whether nothing bumps into this class of entity: {@code canBeCollidedWith} is Entity's own, which says no. */
    private static final ClassValue<Boolean> SOFT = new ClassValue<Boolean>() {
        @Override protected Boolean computeValue(Class<?> c) { return own(c, Entity.class, "canBeCollidedWith", MethodType.methodType(boolean.class)); }
    };
    /** Whether this class of entity bumps only into those: {@code canCollideWith} is Entity's own. */
    private static final ClassValue<Boolean> BUMPS = new ClassValue<Boolean>() {
        @Override protected Boolean computeValue(Class<?> c) { return own(c, Entity.class, "canCollideWith", MethodType.methodType(boolean.class, Entity.class)); }
    };
    /** Whether this class of entity stands on no liquid: only a living one is asked, and LivingEntity's own answer is no. */
    static final ClassValue<Boolean> SINKS = new ClassValue<Boolean>() {
        @Override protected Boolean computeValue(Class<?> c) { return !LivingEntity.class.isAssignableFrom(c) || own(c, LivingEntity.class, "canStandOnFluid", MethodType.methodType(boolean.class, FluidState.class)); }
    };

    static boolean own(Class<?> c, Class<?> by, String name, MethodType type) {
        try { return LOOKUP.revealDirect(LOOKUP.findVirtual(c, name, type)).getDeclaringClass() == by; }
        catch (IllegalAccessException hidden) { // a class its mod does not make public
            try { return c.getMethod(name, type.parameterArray()).getDeclaringClass() == by; } catch (Throwable t) { return false; }
        } catch (Throwable t) { return false; }
    }

    private static final int FOUND = 1152;
    static final ByteBuffer AT = Moves.room(44), Q = Moves.room(80), OUT = Moves.room(40), CUBES = Moves.room(FOUND * 4);
    static final long ATA = Moves.address(AT), QA = Moves.address(Q), OUTA = Moves.address(OUT), CUBESA = Moves.address(CUBES);

    /** The chunks of the last {@link #sections}, by z, x. */
    static final BlockGetter[] CHUNKS = new BlockGetter[4];
    static final BlockPos.MutableBlockPos POS = new BlockPos.MutableBlockPos();

    /** Run by the patched Entity's class initialiser. */
    static void start() { Moves.solids = new HyperMove(); }

    // ---- entities in the way ----

    @Override public void added(Object o) {
        if (!(o instanceof Entity) || SOFT.get(o.getClass())) return;
        Entity e = (Entity) o;
        Level l = e.level();
        Near n = (Near) l.mchyper$solids;
        if (n == null) l.mchyper$solids = n = new Near();
        e.mchyper$solidIn = n;
        n.merge(e, 1, Integer::sum);
    }

    @Override public void removed(Object o) {
        if (!(o instanceof Entity)) return;
        Entity e = (Entity) o;
        Near n = (Near) e.mchyper$solidIn;
        if (n != null) n.computeIfPresent(e, (k, v) -> v == 1 ? null : v - 1);
    }

    /** Whether the game's search for entities in the way would find none; a wider box than the game's only sends more to the game. */
    private static boolean clear(Entity e, Level l, double ax, double ay, double az, double bx, double by, double bz) {
        if (!BUMPS.get(e.getClass()) || !SINKS.get(e.getClass()) || !l.getPartEntities().isEmpty()) return false;
        Near n = (Near) l.mchyper$solids;
        if (n == null || n.isEmpty()) return true;
        if (n.size() > 256) return false;
        for (Entity o : n.keySet()) {
            if (o == e) continue;
            AABB b = o.getBoundingBox();
            if (b.minX < bx && b.maxX > ax && b.minY < by && b.maxY > ay && b.minZ < bz && b.maxZ > az) return false;
        }
        return true;
    }

    // ---- blocks ----

    static int floor(double v) { int i = (int) v; return v < i ? i - 1 : i; }

    /** Finds the maps of the sections a box can touch blocks of; false when the game must answer. */
    private static boolean sections(CollisionGetter l, double ax, double ay, double az, double bx, double by, double bz) {
        return blocks(l, floor(ax - 1e-7) - 1, floor(ay - 1e-7) - 1, floor(az - 1e-7) - 1, floor(bx + 1e-7) + 1, floor(by + 1e-7) + 1, floor(bz + 1e-7) + 1);
    }

    /** The same for the blocks from a to b, both in it. */
    static boolean blocks(CollisionGetter l, int ax, int ay, int az, int bx, int by, int bz) {
        int sx = ax >> 4, sy = ay >> 4, sz = az >> 4, nx = (bx >> 4) - sx, ny = (by >> 4) - sy, nz = (bz >> 4) - sz;
        if (nx > 1 || ny > 1 || nz > 1 || nx < 0 || ny < 0 || nz < 0) return false;
        AT.putInt(0, sx).putInt(4, sy).putInt(8, sz);
        for (int k = 0; k < 2; k++) for (int i = 0; i < 2; i++) {
            LevelChunkSection[] all = null;
            int low = 0;
            CHUNKS[k * 2 + i] = null;
            if (k <= nz && i <= nx) {
                Object c = l.getChunkForCollisions(sx + i, sz + k);
                if (c != null) { // the game skips every block of a chunk that is not loaded
                    if (c.getClass() != LevelChunk.class) return false;
                    LevelChunk chunk = (LevelChunk) c;
                    CHUNKS[k * 2 + i] = chunk;
                    all = chunk.getSections();
                    low = chunk.getMinBuildHeight() >> 4;
                }
            }
            for (int j = 0; j < 2; j++) {
                int slot = 0, s = sy + j - low;
                if (all != null && j <= ny && s >= 0 && s < all.length && !all[s].hasOnlyAir()) {
                    PalettedContainer<?> p = all[s].getStates();
                    slot = p.mchyper$slot;
                    if (slot == 0 && (slot = Moves.build(p)) == 0) return false;
                }
                AT.putInt((3 + j * 4 + k * 2 + i) * 4, slot);
            }
        }
        return true;
    }

    // ---- with a mod's hand in block shapes ----

    /** The game's shape of a block for this mover; null where no chunk is loaded. */
    private static VoxelShape shape(Level l, CollisionContext who, int x, int y, int z) {
        BlockGetter c = CHUNKS[((z >> 4) - AT.getInt(8)) * 2 + (x >> 4) - AT.getInt(0)];
        if (c == null) return null;
        POS.set(x, y, z);
        return c.getBlockState(POS).getCollisionShape(l, POS, who);
    }

    private static final ByteBuffer WET = Moves.room(16);
    private static final long WETA = Moves.address(WET);
    /** The liquids already asked about in one step: the block, what is above it, how high it is. */
    private static final Object[] LIQUID = new Object[16];
    private static final int[] HIGH = new int[8];

    /**
     * Whether the game, asked for this mover, says every liquid in the box stops nothing. Where all hooks were read (Moves.once), the answer hangs on
     * the mover, the liquid, what is above it and its height, so each such kind is asked once; a box over two chunks is asked block by block, since
     * the game's own questions also mark chunks as used, in their order.
     */
    private static boolean sinks(Level l, CollisionContext who, double x0, double y0, double z0, double x1, double y1, double z1) {
        int ax = floor(x0 - 1e-7), ay = floor(y0 - 1e-7), az = floor(z0 - 1e-7), w = floor(x1 + 1e-7) + 1 - ax, h = floor(y1 + 1e-7) + 1 - ay, d = floor(z1 + 1e-7) + 1 - az;
        if (w > 16 || h > 16 || d > 16 || w * h * d > 128) return false;
        WET.putLong(0, 0).putLong(8, 0);
        if (AroundNative.inPlane(Moves.maps(), Moves.mapWords(), ATA, 11, 5, ax, ay, az, w, h, d, WETA, 2) < 1) return false;
        boolean once = Moves.once && ax >> 4 == ax + w - 1 >> 4 && az >> 4 == az + d - 1 >> 4;
        int seen = 0;
        for (int part = 0; part < 2; part++) for (long m = WET.getLong(part * 8); m != 0; m &= m - 1) {
            int bit = part * 64 + Long.numberOfTrailingZeros(m), x = ax + bit % w, y = ay + bit / w % h, z = az + bit / w / h;
            BlockGetter c = CHUNKS[((z >> 4) - AT.getInt(8)) * 2 + (x >> 4) - AT.getInt(0)];
            if (c == null) continue;
            if (once) {
                Object above = c.getBlockState(POS.set(x, y + 1, z)), is = c.getBlockState(POS.set(x, y, z));
                boolean had = false;
                for (int i = 0; i < seen && !had; i++) had = LIQUID[i * 2] == is && LIQUID[i * 2 + 1] == above && HIGH[i] == y;
                if (had) continue;
                if (seen < HIGH.length) { LIQUID[seen * 2] = is; LIQUID[seen * 2 + 1] = above; HIGH[seen++] = y; }
            }
            VoxelShape s = shape(l, who, x, y, z);
            if (s != null && !s.isEmpty()) return false;
        }
        return true;
    }

    /** Whether the game, asked for this mover, says the first {@code n} blocks found are whole cubes and the one at this place, if not one of them, stops nothing. */
    private static boolean agrees(Level l, Entity e, CollisionContext who, int n, double x, double y, double z) {
        int ax = floor(x), ay = floor(y), az = floor(z);
        boolean solid = false;
        Object asked = null;
        int high = 0;
        for (int i = 0; i < n; i++) {
            int cx = CUBES.getInt(i * 12), cy = CUBES.getInt(i * 12 + 4), cz = CUBES.getInt(i * 12 + 8);
            solid |= cx == ax && cy == ay && cz == az;
            if (Moves.once) { // the hooks look at the mover, the block and its height: the same block beside it gets the same answer
                BlockGetter c = CHUNKS[((cz >> 4) - AT.getInt(8)) * 2 + (cx >> 4) - AT.getInt(0)];
                Object is = c == null ? null : c.getBlockState(POS.set(cx, cy, cz));
                if (is != null && is == asked && high == cy) continue;
                asked = is;
                high = cy;
            }
            if (shape(l, who, cx, cy, cz) != Shapes.block()) return false;
        }
        int under = floor(e.getBoundingBox().minY + 1e-5) - 1;
        if (!solid) {
            BlockGetter c = Moves.once && ay > under ? CHUNKS[((az >> 4) - AT.getInt(8)) * 2 + (ax >> 4) - AT.getInt(0)] : null;
            // of the hooks that were read, one makes air carry, and only from below: air beside the body is empty whoever asks
            if (c == null || !c.getBlockState(POS.set(ax, ay, az)).isAir()) {
                VoxelShape s = shape(l, who, ax, ay, az);
                if (s != null && !s.isEmpty()) return false;
            }
        }
        // a mod can make air carry its wearer: every block of air below the feet then does, and one of them tells
        if (under == ay || under >> 4 < AT.getInt(4)) return true;
        BlockGetter c = CHUNKS[((az >> 4) - AT.getInt(8)) * 2 + (ax >> 4) - AT.getInt(0)];
        if (c == null || !c.getBlockState(POS.set(ax, under, az)).isAir()) return true;
        VoxelShape s = shape(l, who, ax, under, az);
        return s == null || s.isEmpty();
    }

    private static void box(AABB b) { Q.putDouble(0, b.minX).putDouble(8, b.minY).putDouble(16, b.minZ).putDouble(24, b.maxX).putDouble(32, b.maxY).putDouble(40, b.maxZ); }

    /** How far {@code e} gets of the step {@code v}, or null when the game must work it out. */
    static Vec3 collide(Entity e, Vec3 v) {
        Level l = e.level();
        if (l.isClientSide || l.isDebug() || !Moves.on(BlockCollisions.class)) return null;
        if (Moves.players && e instanceof net.minecraft.world.entity.player.Player) { Moves.fallback(); return null; }
        double x = v.x, y = v.y, z = v.z;
        if (x * x + y * y + z * z == 0.0) return v;
        AABB b = e.getBoundingBox();
        float up = e.maxUpStep();
        double ax = b.minX + Math.min(x, 0), ay = b.minY + Math.min(y, 0) - 1e-5, az = b.minZ + Math.min(z, 0),
            bx = b.maxX + Math.max(x, 0), by = b.maxY + Math.max(y, 0) + Math.max(up, 0), bz = b.maxZ + Math.max(z, 0);
        if (l.getWorldBorder().getDistanceToBorder(e) < 2 * Math.max(Math.max(bx - ax, bz - az), 1) + 1
            || !clear(e, l, ax - 1e-6, ay - 1e-6, az - 1e-6, bx + 1e-6, by + 1e-6, bz + 1e-6) || !sections(l, ax, ay, az, bx, by, bz)) { Moves.fallback(); return null; }
        box(b);
        Q.putDouble(48, x).putDouble(56, y).putDouble(64, z).putDouble(72, up);
        long r = MoveNative.step(Moves.maps(), Moves.mapWords(), ATA, 11, QA, 10, e.onGround() ? 1 : 0, OUTA, 5, CUBESA, FOUND);
        if (r == 1) { Moves.fallback(); return null; }
        if (r != 2 && r != 3) { Moves.mismatch("a movement step stopped in Blood"); return null; }
        if (Moves.asks) {
            CollisionContext who = CollisionContext.of(e);
            if (!sinks(l, who, ax, ay, az, bx, by, bz) || !agrees(l, e, who, r == 2 ? 0 : (int) (OUT.getDouble(24) + OUT.getDouble(32)), (b.minX + b.maxX) / 2, b.minY + 1e-3, (b.minZ + b.maxZ) / 2)) { Moves.fallback(); return null; }
        }
        Vec3 got = r == 2 ? v : new Vec3(OUT.getDouble(0), OUT.getDouble(8), OUT.getDouble(16));
        if (!Moves.sample()) return got;
        Vec3 want = e.mchyper$collide(v);
        Moves.verified();
        if (same(got.x, want.x) && same(got.y, want.y) && same(got.z, want.z)) return got;
        Moves.mismatch(e.getClass().getName() + " at " + b.minX + " " + b.minY + " " + b.minZ + " size " + (b.maxX - b.minX) + "x" + (b.maxY - b.minY) + " step " + x + " " + y + " " + z + " up " + up + " ground " + e.onGround()
            + ": Blood " + got.x + " " + got.y + " " + got.z + ", the game " + want.x + " " + want.y + " " + want.z);
        return want;
    }

    private static boolean same(double a, double b) { return Double.doubleToRawLongBits(a) == Double.doubleToRawLongBits(b); }

    /** Stands in for {@code level.findSupportingBlock(entity, box)}. */
    static Optional<BlockPos> standsOn(Level l, Entity e, AABB b) {
        if (l.isClientSide || l.isDebug() || !Moves.on(BlockCollisions.class)) return l.findSupportingBlock(e, b);
        if (!SINKS.get(e.getClass()) || !sections(l, b.minX, b.minY, b.minZ, b.maxX, b.maxY, b.maxZ)) { Moves.fallback(); return l.findSupportingBlock(e, b); }
        box(b);
        Vec3 p = e.position();
        Q.putDouble(48, p.x).putDouble(56, p.y).putDouble(64, p.z);
        long r = MoveNative.standsOn(Moves.maps(), Moves.mapWords(), ATA, 11, QA, 9, CUBESA, FOUND);
        if (r == 1) { Moves.fallback(); return l.findSupportingBlock(e, b); }
        if (r != 2 && r != 3) { Moves.mismatch("a ground check stopped in Blood"); return l.findSupportingBlock(e, b); }
        // the nearest block is the answer whatever a mod makes of those further away
        if (Moves.asks) {
            CollisionContext who = CollisionContext.of(e);
            if (!sinks(l, who, b.minX, b.minY, b.minZ, b.maxX, b.maxY, b.maxZ) || !agrees(l, e, who, r - 2 > 0 ? 1 : 0, r == 2 ? (b.minX + b.maxX) / 2 : CUBES.getInt(0), r == 2 ? b.minY : CUBES.getInt(4), r == 2 ? (b.minZ + b.maxZ) / 2 : CUBES.getInt(8))) { Moves.fallback(); return l.findSupportingBlock(e, b); }
        }
        Optional<BlockPos> got = r == 2 ? Optional.empty() : Optional.of(new BlockPos(CUBES.getInt(0), CUBES.getInt(4), CUBES.getInt(8)));
        if (!Moves.sample()) return got;
        Optional<BlockPos> want = l.findSupportingBlock(e, b);
        Moves.verified();
        if (!got.equals(want)) Moves.mismatch(e.getClass().getName() + " at " + p.x + " " + p.y + " " + p.z + " stands on " + got + " in Blood, " + want + " in the game");
        return want;
    }
}
