// Blocks that grow over the faces of others (sculk veins, lichen) as features of new land spread them. From one block the game tries up to 72 faces, and of each it
// first asks what costs most: the block it would hang on, how far away it is, which face. Here the first question is whether anything may grow in that place at
// all, which it nearly never may. All of it only reads the land, so the answers are the same in any order; what is placed is placed by the game, in its order.
package net.minecraft.world.level.block;

import mchyper.bridge.*;
import net.minecraft.core.*;
import net.minecraft.server.level.WorldGenRegion;
import net.minecraft.tags.BlockTags;
import net.minecraft.world.level.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.material.*;

final class HyperFaces {
    private static final Direction[] ALL = Direction.values();
    private static final ClassValue<Boolean> PLAIN = new ClassValue<Boolean>() {
        @Override protected Boolean computeValue(Class<?> c) {
            return Goals.plain(c, MultifaceBlock.class, "isFaceSupported", Direction.class) && Goals.plain(c, MultifaceBlock.class, "isValidStateForPlacement", BlockGetter.class, BlockState.class, BlockPos.class, Direction.class);
        }
    };

    private static final ThreadLocal<HyperFaces> POOL = ThreadLocal.withInitial(HyperFaces::new);

    private WorldGenRegion level;
    private BlockPos from;
    private MultifaceSpreader.SpreadConfig rule;
    /** 0: the rule answers itself, 1: the game's own rule, 2: that of sculk veins. */
    private int kind;
    private MultifaceBlock block;
    private boolean check;
    private boolean busy;
    private final BlockPos.MutableBlockPos p = new BlockPos.MutableBlockPos();
    /** Of the 27 places around the block: 0 not looked at yet, 1 nothing may grow there, 2 it may. Forgotten whenever something was placed. */
    private final byte[] room = new byte[27];

    private HyperFaces() {}

    private void reset(WorldGenRegion level, BlockPos from, MultifaceSpreader.SpreadConfig rule) {
        this.level = level;
        this.from = from;
        this.rule = rule;
        int k = rule.getClass() == MultifaceSpreader.DefaultSpreaderConfig.class ? 1 : rule.getClass() == SculkVeinBlock.SculkVeinSpreaderConfig.class ? 2 : 0;
        block = k == 0 ? null : ((MultifaceSpreader.DefaultSpreaderConfig) rule).block;
        kind = k != 0 && PLAIN.get(block.getClass()) ? k : 0;
        check = Lands.FACES.sample();
        if (kind == 0) Lands.FACES.fallback(); else Lands.FACES.count();
        if (check) Lands.FACES.verified();
        java.util.Arrays.fill(room, (byte) 0);
    }

    /** How many faces it grew on, or -1 when the game does it. */
    static long spread(MultifaceSpreader s, BlockState state, LevelAccessor in, BlockPos pos, boolean later) {
        if (!Lands.FACES.on() || in.getClass() != WorldGenRegion.class || s.getClass() != MultifaceSpreader.class) return -1;
        MultifaceSpreader.SpreadConfig rule = s.config;
        HyperFaces pooled = POOL.get();
        HyperFaces h = pooled.busy ? new HyperFaces() : pooled;
        h.busy = true;
        try {
            h.reset((WorldGenRegion) in, pos.immutable(), rule);
            long n = 0;
            for (Direction side : ALL) if (rule.canSpreadFrom(state, side)) for (Direction to : ALL) {
                if (to.getAxis() == side.getAxis() || !rule.isOtherBlockValidAsSource(state) && (!rule.hasFace(state, side) || rule.hasFace(state, to))) continue;
                for (MultifaceSpreader.SpreadType t : rule.getSpreadTypes()) if (h.can(t, to, side)) {
                    if (s.spreadToFace(in, t.getSpreadPos(pos, to, side), later).isPresent()) n++;
                    java.util.Arrays.fill(h.room, (byte) 0);
                    break;
                }
            }
            return n;
        } finally {
            h.level = null;
            h.from = null;
            h.rule = null;
            h.block = null;
            h.busy = false;
        }
    }

    private boolean can(MultifaceSpreader.SpreadType t, Direction to, Direction side) {
        int x = from.getX(), y = from.getY(), z = from.getZ();
        Direction face;
        if (kind == 0) return rule.canSpreadInto(level, from, t.getSpreadPos(from, to, side));
        if (t == MultifaceSpreader.SpreadType.SAME_POSITION) face = to;
        else {
            x += to.getStepX(); y += to.getStepY(); z += to.getStepZ();
            if (t == MultifaceSpreader.SpreadType.SAME_PLANE) face = side;
            else if (t == MultifaceSpreader.SpreadType.WRAP_AROUND) { x += side.getStepX(); y += side.getStepY(); z += side.getStepZ(); face = to.getOpposite(); }
            else return rule.canSpreadInto(level, from, t.getSpreadPos(from, to, side));
        }
        boolean can = can(x, y, z, face);
        if (check) {
            boolean game = rule.canSpreadInto(level, from, t.getSpreadPos(from, to, side));
            if (game != can) { Lands.FACES.mismatch("growing from " + from + " to " + x + "," + y + "," + z + " " + face + " is " + game); return game; }
        }
        return can;
    }

    private boolean can(int x, int y, int z, Direction face) {
        int i = (x - from.getX() + 1) * 9 + (y - from.getY() + 1) * 3 + z - from.getZ() + 1;
        if (room[i] == 1) return false;
        BlockState at = level.getBlockState(p.set(x, y, z));
        if (room[i] == 0 && (room[i] = (byte) (room(at) ? 2 : 1)) == 1) return false;
        if (at.is(block) && MultifaceBlock.hasFace(at, face)) return false;
        BlockPos on = new BlockPos(x + face.getStepX(), y + face.getStepY(), z + face.getStepZ());
        BlockState holds = level.getBlockState(on);
        if (kind == 2) {
            if (holds.is(Blocks.SCULK) || holds.is(Blocks.SCULK_CATALYST) || holds.is(Blocks.MOVING_PISTON)) return false;
            if (Math.abs(x - from.getX()) + Math.abs(y - from.getY()) + Math.abs(z - from.getZ()) == 2) {
                BlockPos behind = from.relative(face.getOpposite());
                if (level.getBlockState(behind).isFaceSturdy(level, behind, face)) return false;
            }
        }
        return MultifaceBlock.canAttachTo(level, face, on, holds);
    }

    /** Whether anything may grow in the place of this block, whatever the face. */
    private boolean room(BlockState s) {
        if (kind == 1) return free(s);
        FluidState f = s.getFluidState();
        return (f.isEmpty() || f.is(Fluids.WATER)) && !s.is(BlockTags.FIRE) && (s.canBeReplaced() || free(s));
    }

    private boolean free(BlockState s) { return s.isAir() || s.is(block) || s.is(Blocks.WATER) && s.getFluidState().isSource(); }
}
