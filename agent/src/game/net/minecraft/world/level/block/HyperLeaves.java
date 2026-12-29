// How far a leaf is from the next log (LeavesBlock.updateDistance): the least of its six neighbours' distances and one more. What a block's distance is never changes, so it is
// kept with the block; whether it is a log is asked of its tags each time. Six neighbours in one chunk are looked up in that chunk.
package net.minecraft.world.level.block;

import mchyper.bridge.Leaves;
import net.minecraft.core.*;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.tags.BlockTags;
import net.minecraft.world.level.*;
import net.minecraft.world.level.block.state.BlockState;

public final class HyperLeaves {
    private static final int[] X = { 0, 0, 0, 0, -1, 1 }, Y = { -1, 1, 0, 0, 0, 0 }, Z = { 0, 0, -1, 1, 0, 0 };
    /** Whether a kind of level looks blocks up as the game's does. */
    private static final ClassValue<Boolean> OWN = new ClassValue<Boolean>() {
        @Override protected Boolean computeValue(Class<?> c) {
            try {
                return ServerLevel.class.isAssignableFrom(c) && c.getMethod("getBlockState", BlockPos.class).getDeclaringClass() == Level.class;
            } catch (ReflectiveOperationException | LinkageError e) { return false; }
        }
    };

    /** The distance a block says it is from a log, 7 for one that says nothing. */
    static int distance(BlockState s) {
        if (!Leaves.PART.on()) return LeavesBlock.mchyper$getDistanceAt(s);
        return at(s);
    }

    private static int at(BlockState s) {
        if (s.is(BlockTags.LOGS)) return 0;
        int d = s.mchyper$leaf;
        return d != 0 ? d : (s.mchyper$leaf = (byte) (s.hasProperty(LeavesBlock.DISTANCE) ? s.getValue(LeavesBlock.DISTANCE) : 7)); // the property starts at 1
    }

    private static final ThreadLocal<BlockPos.MutableBlockPos> POS = ThreadLocal.withInitial(BlockPos.MutableBlockPos::new);

    static BlockState updateDistance(BlockState leaf, LevelAccessor level, BlockPos of) {
        if (!Leaves.PART.on()) return null;
        int x = of.getX(), y = of.getY(), z = of.getZ(), near = 7;
        BlockPos.MutableBlockPos p = POS.get();
        // the first look makes this chunk the one last used, and the other five would find it so
        boolean inside = (x + 1 & 15) > 1 && (z + 1 & 15) > 1;
        if (inside && y > level.getMinBuildHeight() && y < level.getMaxBuildHeight() - 1 && Leaves.plain && OWN.get(level.getClass())) {
            net.minecraft.world.level.chunk.LevelChunk c = ((Level) level).getChunk(x >> 4, z >> 4);
            for (int i = 0; i < 6 && near != 1; i++) near = Math.min(near, at(c.getBlockState(p.set(x + X[i], y + Y[i], z + Z[i]))) + 1);
        } else for (int i = 0; i < 6 && near != 1; i++) near = Math.min(near, at(level.getBlockState(p.set(x + X[i], y + Y[i], z + Z[i]))) + 1);
        BlockState now = leaf.setValue(LeavesBlock.DISTANCE, near);
        if (!Leaves.PART.sample()) return now;
        BlockState theirs = LeavesBlock.mchyper$updateDistance(leaf, level, of);
        Leaves.PART.verified();
        if (theirs != now) Leaves.PART.mismatch("a leaf at " + of.getX() + " " + of.getY() + " " + of.getZ() + " is " + near + " from a log");
        return theirs;
    }
}
