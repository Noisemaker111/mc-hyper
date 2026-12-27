// Where a block of water flows to (FlowingFluid.getSpread): Blood looks for the nearest way down on each side (blood-dropin/spread.blood), over the maps movement
// and path searches keep. The game still says what the water there would be. Where a shape is neither empty nor a whole cube, or a block holds water its own way, the game looks itself.
package net.minecraft.world.level.material;

import java.nio.ByteBuffer;
import java.util.*;
import mchyper.bridge.*;
import net.minecraft.core.*;
import net.minecraft.world.entity.HyperAround;
import net.minecraft.world.level.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.phys.shapes.*;

public final class HyperSpread implements Spreads.Water {
    // as in spread.blood
    private static final int EMPTY = 1, WHOLE = 2, HOLDS = 4, OWN = 8, SOURCE = 16, WATER = 32, NEVER = 2047;
    private static final ByteBuffer AT = Moves.room(44);
    private static final long ATA = Moves.address(AT);
    /** The game's own order (Direction.Plane.HORIZONTAL). */
    private static final Direction[] SIDES = { Direction.NORTH, Direction.EAST, Direction.SOUTH, Direction.WEST };

    @Override public int of(Object o) {
        BlockState s = (BlockState) o;
        Block b = s.getBlock();
        FluidState f = s.getFluidState();
        int is = f.getType().isSame(Fluids.WATER) ? f.isSource() ? WATER | SOURCE : WATER : 0;
        if (!b.hasDynamicShape()) {
            VoxelShape shape = s.getCollisionShape(EmptyBlockGetter.INSTANCE, BlockPos.ZERO);
            if (shape == Shapes.block()) is |= WHOLE;
            else if (shape.isEmpty()) is |= EMPTY;
        }
        return is | (b instanceof LiquidBlockContainer ? OWN : Fluids.FLOWING_WATER.canHoldFluid(EmptyBlockGetter.INSTANCE, BlockPos.ZERO, s, Fluids.FLOWING_WATER) ? HOLDS : 0);
    }

    /** What {@code getSpread} answers, or null when the game must look. */
    static Map<Direction, FluidState> spread(FlowingFluid f, Level l, BlockPos p, BlockState from) {
        if (f != Fluids.FLOWING_WATER && f != Fluids.WATER || l.isClientSide || l.isDebug() || !Spreads.PART.on() || !Moves.on(BlockCollisions.class)) return null;
        if (Spreads.water == null) { Spreads.water = new HyperSpread(); HyperAround.learnWater(); }
        int x = p.getX(), y = p.getY(), z = p.getZ();
        if (!sections(l, x, y, z)) { Spreads.PART.fallback(); return null; }
        long r = SpreadNative.slopes(Moves.maps(), Moves.mapWords(), ATA, 11, HyperAround.WATERSA, 256, x, y, z);
        if (r == 1) { Spreads.PART.fallback(); return null; }
        if (r == 0) { Spreads.PART.mismatch("a water search stopped in Blood"); return null; }
        Map<Direction, FluidState> got = new EnumMap<>(Direction.class);
        int best = 1000;
        for (int i = 0; i < 4; i++) {
            BlockPos q = p.relative(SIDES[i]);
            FluidState there = f.getNewLiquid(l, q, l.getBlockState(q));
            int far = (int) (r >> i * 11) & 2047;
            if (far == NEVER) continue;
            if (far < best) got.clear();
            if (far <= best) { got.put(SIDES[i], there); best = far; }
        }
        for (int i = 0; i < 4; i++) if ((r >> 44 + i & 1) != 0) l.getChunk((x - 5 >> 4) + (i & 1), (z - 5 >> 4) + (i >> 1)); // the game marks each chunk it reads as used
        if (!Spreads.PART.sample()) return got;
        Map<Direction, FluidState> want = f.mchyper$spread(l, p, from);
        Spreads.PART.verified();
        if (!got.equals(want)) Spreads.PART.mismatch("water at " + x + " " + y + " " + z + " flows " + got.keySet() + " in Blood, " + want.keySet() + " in the game");
        return want;
    }

    /** The map slots of the blocks within five of it, and the one below. */
    private static boolean sections(Level l, int x, int y, int z) {
        int sx = x - 5 >> 4, sy = y - 1 >> 4, sz = z - 5 >> 4, nx = (x + 5 >> 4) - sx, ny = (y >> 4) - sy, nz = (z + 5 >> 4) - sz;
        AT.putInt(0, sx).putInt(4, sy).putInt(8, sz);
        for (int k = 0; k <= nz; k++) for (int i = 0; i <= nx; i++) {
            Object c = l.getChunkForCollisions(sx + i, sz + k);
            if (c == null || c.getClass() != LevelChunk.class) return false; // the game would load it
            LevelChunkSection[] all = ((LevelChunk) c).getSections();
            int low = ((LevelChunk) c).getMinBuildHeight() >> 4;
            for (int j = 0; j <= ny; j++) {
                int slot = 0, s = sy + j - low;
                if (s >= 0 && s < all.length && !all[s].hasOnlyAir()) {
                    PalettedContainer<?> p = all[s].getStates();
                    slot = p.mchyper$slot != 0 ? p.mchyper$slot : Moves.build(p);
                    if (slot == 0) return false;
                }
                AT.putInt((3 + j * 4 + k * 2 + i) * 4, slot);
            }
        }
        return true;
    }
}
