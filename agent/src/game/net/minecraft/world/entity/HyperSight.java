// Whether a creature sees another (LivingEntity.hasLineOfSight): Blood follows the ray through the maps movement keeps (blood-dropin/sight.blood). It stops
// at each new section, whose chunk is asked for as the game asks, in the same order, and at each block only the game can judge: that block's shape is then
// the game's own, met by the game's own code, and the ray goes on from there.
package net.minecraft.world.entity;

import java.nio.ByteBuffer;
import mchyper.bridge.*;
import net.minecraft.core.BlockPos;
import net.minecraft.world.level.*;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.phys.*;
import net.minecraft.world.phys.shapes.CollisionContext;

final class HyperSight {
    private HyperSight() {}

    // as in sight.blood
    private static final int IN_SIGHT = 1, HIDDEN = 2, SECTION = 3, LOOK = 4, SINKS = 1, STRICT = 2, UNMAPPED = 4;
    private static final ByteBuffer RAY = Moves.room(96), CELL = Moves.room(44);
    private static final long RAYA = Moves.address(RAY), CELLA = Moves.address(CELL);
    private static boolean busy;

    /** Whether a kind of level says itself what its blocks are. */
    private static final ClassValue<Boolean> PLAIN = new ClassValue<Boolean>() {
        @Override protected Boolean computeValue(Class<?> c) { return Goals.plain(c, Level.class, "getBlockState", BlockPos.class) && Goals.plain(c, Level.class, "clip", ClipContext.class); }
    };

    /** 0 when the game looks itself, else 1 and whether {@code a} sees {@code b}. */
    static int sees(LivingEntity a, Entity b) {
        if (!Goals.SIGHT.on() || !Moves.on(BlockCollisions.class)) return 0;
        Level l = a.level();
        if (b.level() != l) return 1;
        if (busy || l.isClientSide || l.isDebug() || !PLAIN.get(l.getClass())) { Goals.SIGHT.fallback(); return 0; }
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
        busy = true;
        int got;
        try { got = Double.compare(x, tx) == 0 && Double.compare(y, ty) == 0 && Double.compare(z, tz) == 0 ? IN_SIGHT : look(l, a, who, flags, x, y, z, tx, ty, tz); } finally { busy = false; }
        if (got == 0) { Goals.SIGHT.mismatch("a line of sight stopped in Blood"); return 0; }
        if (Goals.SIGHT.sample()) {
            boolean own = l.clip(new ClipContext(new Vec3(x, y, z), new Vec3(tx, ty, tz), ClipContext.Block.COLLIDER, ClipContext.Fluid.NONE, a)).getType() == HitResult.Type.MISS;
            Goals.SIGHT.verified();
            if (own != (got == IN_SIGHT)) {
                Goals.SIGHT.mismatch("from " + x + " " + y + " " + z + " to " + tx + " " + ty + " " + tz + " the game says " + own);
                return own ? 2 : 1;
            }
        }
        return got == IN_SIGHT ? 2 : 1;
    }

    private static int look(Level l, LivingEntity a, CollisionContext who, int flags, double x, double y, double z, double tx, double ty, double tz) {
        RAY.putDouble(0, x).putDouble(8, y).putDouble(16, z).putDouble(24, tx).putDouble(32, ty).putDouble(40, tz);
        CELL.putInt(40, flags);
        BlockPos.MutableBlockPos p = null;
        Vec3 from = null, to = null;
        for (int go = 0; ; ) {
            int r = (int) SightNative.sight(Moves.maps(), Moves.mapWords(), RAYA, 12, CELLA, 11, go);
            if (r != SECTION && r != LOOK) return r;
            int cx = CELL.getInt(0), cy = CELL.getInt(4), cz = CELL.getInt(8);
            if (r == SECTION) {
                int slot = slot(l, cx >> 4, cy, cz >> 4);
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
    private static int slot(Level l, int x, int y, int z) {
        if (y < l.getMinBuildHeight() || y >= l.getMaxBuildHeight()) return 0;
        LevelChunk c = l.getChunk(x, z);
        if (c.getClass() != LevelChunk.class) return -1;
        LevelChunkSection s = c.getSections()[(y >> 4) - (l.getMinBuildHeight() >> 4)];
        if (s.hasOnlyAir()) return 0;
        PalettedContainer<?> p = s.getStates();
        int slot = p.mchyper$slot != 0 ? p.mchyper$slot : Moves.build(p);
        return slot == 0 ? -1 : slot;
    }
}
