// Whether a creature sees another (LivingEntity.hasLineOfSight): Blood follows the ray through the maps movement keeps (blood-dropin/sight.blood). It stops
// at each new section, whose chunk is asked for as the game asks, in the same order, and at each block only the game can judge: that block's shape is then
// the game's own, met by the game's own code, and the ray goes on from there.
package net.minecraft.world.entity;

import java.nio.ByteBuffer;
import java.util.ArrayList;
import mchyper.bridge.*;
import net.minecraft.core.BlockPos;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.level.*;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.level.material.FluidState;
import net.minecraft.world.phys.*;
import net.minecraft.world.phys.shapes.CollisionContext;

final class HyperRay {
    private HyperRay() {}

    // as in sight.blood
    private static final int IN_SIGHT = 1, HIDDEN = 2, SECTION = 3, LOOK = 4, SINKS = 1, STRICT = 2, UNMAPPED = 4;
    private static final ByteBuffer RAY = Moves.room(96), CELL = Moves.room(44);
    private static final long RAYA = Moves.address(RAY), CELLA = Moves.address(CELL);
    private static boolean busy;

    /** The chunks a ray went through, for the game's own code to follow it again: asked of the level, they would be asked for twice, and its cache left another way. */
    private static final class Again implements BlockGetter {
        final Level level;
        final ArrayList<LevelChunk> chunks = new ArrayList<>();
        final ArrayList<Long> where = new ArrayList<>();
        /** The game's ray went on into a chunk this one never came to. */
        boolean further;
        Again(Level level) { this.level = level; }
        static long key(int x, int z) { return (long) x << 32 | z & 0xffffffffL; }
        void came(int x, int z, LevelChunk c) { where.add(key(x, z)); chunks.add(c); }
        private LevelChunk at(BlockPos p) {
            int i = where.indexOf(key(p.getX() >> 4, p.getZ() >> 4));
            if (i < 0) {
                further = true;
                throw new IllegalStateException();
            }
            return chunks.get(i);
        }
        @Override public BlockState getBlockState(BlockPos p) { return p.getY() < getMinBuildHeight() || p.getY() >= level.getMaxBuildHeight() ? Blocks.VOID_AIR.defaultBlockState() : at(p).getBlockState(p); }
        @Override public FluidState getFluidState(BlockPos p) { return getBlockState(p).getFluidState(); }
        @Override public BlockEntity getBlockEntity(BlockPos p) { return at(p).getBlockEntity(p); }
        @Override public int getHeight() { return level.getHeight(); }
        @Override public int getMinBuildHeight() { return level.getMinBuildHeight(); }
    }

    /** 0 when the game looks itself, else 1 and whether {@code a} sees {@code b}. */
    static int sees(LivingEntity a, Entity b) {
        if (!Goals.SIGHT.on() || !Moves.on(BlockCollisions.class)) return 0;
        Level l = a.level();
        if (b.level() != l) return 1;
        if (busy || !(l instanceof ServerLevel) || l.isDebug()) { Goals.SIGHT.fallback(); return 0; }
        double x = a.getX(), y = a.getEyeY(), z = a.getZ(), tx = b.getX(), ty = b.getEyeY(), tz = b.getZ();
        double dx = tx - x, dy = ty - y, dz = tz - z;
        if (Math.sqrt(dx * dx + dy * dy + dz * dz) > 128.0) return 1;
        CollisionContext who = null;
        int flags = HyperMove.SINKS.get(a.getClass()) ? SINKS : 0;
        if (Moves.asks) {
            flags |= STRICT;
            who = CollisionContext.of(a);
            if (!Blocks.AIR.defaultBlockState().getCollisionShape(l, a.blockPosition(), who).isEmpty()) { Goals.SIGHT.fallback(); return 0; }
        }
        boolean check = Goals.SIGHT.sample();
        Again again = check ? new Again(l) : null;
        busy = true;
        int got;
        try { got = Double.compare(x, tx) == 0 && Double.compare(y, ty) == 0 && Double.compare(z, tz) == 0 ? IN_SIGHT : look(l, again, a, who, flags, x, y, z, tx, ty, tz); } finally { busy = false; }
        if (got == 0) { Goals.SIGHT.mismatch("a line of sight stopped in Blood"); return 0; }
        if (!check) return got == IN_SIGHT ? 2 : 1;
        boolean own;
        try {
            own = again.clip(new ClipContext(new Vec3(x, y, z), new Vec3(tx, ty, tz), ClipContext.Block.COLLIDER, ClipContext.Fluid.NONE, a)).getType() == HitResult.Type.MISS;
        } catch (RuntimeException e) { // a mod's shape that will look at nothing but a level; counted, for a check that never works is none
            if (again.further) {
                Goals.SIGHT.mismatch("from " + x + " " + y + " " + z + " to " + tx + " " + ty + " " + tz + " the game's ray goes further");
                return 0;
            }
            Goals.SIGHT.fallback();
            return got == IN_SIGHT ? 2 : 1;
        }
        Goals.SIGHT.verified();
        if (own == (got == IN_SIGHT)) return own ? 2 : 1;
        Goals.SIGHT.mismatch("from " + x + " " + y + " " + z + " to " + tx + " " + ty + " " + tz + " the game says " + own);
        return own ? 2 : 1;
    }

    private static int look(Level l, Again again, LivingEntity a, CollisionContext who, int flags, double x, double y, double z, double tx, double ty, double tz) {
        RAY.putDouble(0, x).putDouble(8, y).putDouble(16, z).putDouble(24, tx).putDouble(32, ty).putDouble(40, tz);
        CELL.putInt(40, flags);
        BlockPos.MutableBlockPos p = null;
        Vec3 from = null, to = null;
        for (int go = 0; ; ) {
            int r = (int) RayNative.sight(Moves.maps(), Moves.mapWords(), RAYA, 12, CELLA, 11, go);
            if (r != SECTION && r != LOOK) return r;
            int cx = CELL.getInt(0), cy = CELL.getInt(4), cz = CELL.getInt(8);
            if (r == SECTION) {
                int slot = slot(l, again, cx >> 4, cy, cz >> 4);
                CELL.putInt(24, cx >> 4).putInt(28, cy >> 4).putInt(32, cz >> 4).putInt(36, Math.max(slot, 0)).putInt(40, slot < 0 ? flags | UNMAPPED : flags);
                go = 1;
                continue;
            }
            if (p == null) {
                p = new BlockPos.MutableBlockPos();
                from = new Vec3(x, y, z);
                to = new Vec3(tx, ty, tz);
                if (who == null) who = CollisionContext.of(a);
            }
            BlockState s = l.getBlockState(p.set(cx, cy, cz));
            if (l.clipWithInteractionOverride(from, to, p, s.getCollisionShape(l, p, who), s) != null) return HIDDEN;
            go = 2;
        }
    }

    /** The map of a section, 0 when it is all air, -1 when it has none. The game asks for a chunk at every block in it, but not above or below the world. */
    private static int slot(Level l, Again again, int x, int y, int z) {
        if (y < l.getMinBuildHeight() || y >= l.getMaxBuildHeight()) return 0;
        LevelChunk c = l.getChunk(x, z);
        if (again != null) again.came(x, z, c);
        if (c.getClass() != LevelChunk.class) return -1;
        LevelChunkSection s = c.getSections()[(y >> 4) - (l.getMinBuildHeight() >> 4)];
        if (s.hasOnlyAir()) return 0;
        PalettedContainer<?> p = s.getStates();
        int slot = p.mchyper$slot != 0 ? p.mchyper$slot : Moves.build(p);
        return slot == 0 ? -1 : slot;
    }
}
