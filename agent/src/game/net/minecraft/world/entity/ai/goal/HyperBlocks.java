// A creature's search for a block to break (RemoveBlockGoal: turtle eggs). The game looks at 15,463 places in turn, nearly always to find nothing. Here the
// places are gone through in the same order, but one is looked at only in a chunk whose sections list the block at all. The game asks for the chunk anew at
// every place, and which chunks its cache holds afterwards comes from that: they are asked for in the same order, but for an ask the cache is sure to answer.
package net.minecraft.world.entity.ai.goal;

import java.util.function.Predicate;
import mchyper.bridge.Goals;
import net.minecraft.core.BlockPos;
import net.minecraft.world.entity.*;
import net.minecraft.world.level.*;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.level.chunk.status.ChunkStatus;

final class HyperBlocks {
    private static final ClassValue<Boolean> GOAL = new ClassValue<Boolean>() {
        @Override protected Boolean computeValue(Class<?> c) { return RemoveBlockGoal.class.isAssignableFrom(c) && Goals.plain(c, RemoveBlockGoal.class, "isValidTarget", LevelReader.class, BlockPos.class); }
    }, MOB = new ClassValue<Boolean>() {
        @Override protected Boolean computeValue(Class<?> c) { return Goals.plain(c, Mob.class, "isWithinRestriction", BlockPos.class) && Goals.plain(c, Mob.class, "hasRestriction"); }
    }, ASKED = new ClassValue<Boolean>() { // whether a kind of block says itself if a creature may break it, which the game asks of every block in reach
        @Override protected Boolean computeValue(Class<?> c) {
            try {
                return !c.getMethod("canEntityDestroy", BlockState.class, BlockGetter.class, BlockPos.class, Entity.class).getDeclaringClass().getName().equals("net.neoforged.neoforge.common.extensions.IBlockExtension");
            } catch (Throwable unknown) { return true; }
        }
    };

    private final RemoveBlockGoal goal;
    private final Level level;
    private final BlockPos from;
    private final boolean check;
    private final int west, north, wide;
    /** For each chunk in reach: 0 not seen yet, 1 without the block, 2 maybe with it. */
    private final byte[] seen;
    /** The chunks a layer asks for, in order, from any state of the cache. */
    private byte[] asks = new byte[256];
    private int asked;

    private HyperBlocks(RemoveBlockGoal g, boolean check) {
        goal = g;
        this.check = check;
        level = g.mob.level();
        from = g.mob.blockPosition();
        west = from.getX() - g.searchRange >> 4;
        north = from.getZ() - g.searchRange >> 4;
        wide = (g.searchRange >> 3) + 2;
        seen = new byte[wide * wide];
    }

    /** 0 when the game searches itself, else 1 and whether a block was found. */
    static int search(MoveToBlockGoal g) {
        if (!Goals.BLOCKS.on() || !(g instanceof RemoveBlockGoal)) return 0;
        if (g.searchRange > 40 || !GOAL.get(g.getClass()) || !MOB.get(g.mob.getClass()) || g.mob.hasRestriction()) { Goals.BLOCKS.fallback(); return 0; }
        HyperBlocks h = new HyperBlocks((RemoveBlockGoal) g, Goals.BLOCKS.sample());
        boolean found = h.search();
        if (h.check) Goals.BLOCKS.verified();
        return found ? 2 : 1;
    }

    private boolean search() {
        boolean first = true, look = true;
        for (int y = goal.verticalSearchStart; y <= goal.verticalSearchRange; y = y > 0 ? -y : 1 - y) {
            if (!look) {
                for (int i = 0; i < asked; i++) ask(asks[i]);
                continue;
            }
            if (layer(y, first)) return true;
            if (first && !check) {
                look = false;
                for (byte b : seen) look |= b == 2;
            }
            first = false;
        }
        return false;
    }

    private ChunkAccess ask(int c) { return level.getChunk(west + c / wide, north + c % wide, ChunkStatus.FULL, false); }

    /**
     * One height of the search, inside out. Two chunks asked for in turn, one, the other, the one again, are both in the cache (it holds four, and drops the
     * oldest): until a third is asked for, asking again changes nothing.
     */
    private boolean layer(int y, boolean first) {
        BlockPos.MutableBlockPos p = new BlockPos.MutableBlockPos();
        int one = -1, two = -1, sureA = -1, sureB = -1;
        int fx = from.getX(), fy = from.getY() + y - 1, fz = from.getZ();
        for (int r = 0; r < goal.searchRange; r++)
            for (int x = 0; x <= r; x = x > 0 ? -x : 1 - x)
                for (int z = x < r && x > -r ? r : 0; z <= r; z = z > 0 ? -z : 1 - z) {
                    int c = ((fx + x >> 4) - west) * wide + (fz + z >> 4) - north;
                    if (c != sureA && c != sureB) {
                        ChunkAccess in = ask(c);
                        if (seen[c] == 0) seen[c] = maybe(in) ? (byte) 2 : 1;
                        if (first) {
                            if (asked == asks.length) asks = java.util.Arrays.copyOf(asks, asked * 2);
                            asks[asked++] = (byte) c;
                        }
                        if (c == one) sureA = sureB = c;
                        else if (c == two) { sureA = c; sureB = one; }
                        else sureA = sureB = -1;
                        if (c != one) { two = one; one = c; }
                    }
                    if (seen[c] == 1 && !check) continue;
                    if (!goal.isValidTarget(level, p.set(fx + x, fy, fz + z))) continue;
                    if (seen[c] == 1) Goals.BLOCKS.mismatch("a block no section lists");
                    goal.blockPos = p;
                    return true;
                }
        return false;
    }

    /** Whether the block may be in reach in a chunk: a section's list may still name one that is gone. */
    private boolean maybe(ChunkAccess c) {
        if (c == null) return false;
        if (c.getClass() != LevelChunk.class || level.isDebug()) return true;
        Block wanted = goal.blockToRemove;
        Predicate<BlockState> is = s -> s.getBlock() == wanted || ASKED.get(s.getBlock().getClass());
        LevelChunkSection[] all = c.getSections();
        int least = from.getY() - 1 - goal.verticalSearchRange - level.getMinBuildHeight() >> 4, most = from.getY() - 1 + goal.verticalSearchRange - level.getMinBuildHeight() >> 4;
        for (int i = Math.max(0, least); i <= most && i < all.length; i++) if (!all[i].hasOnlyAir() && all[i].getStates().maybeHas(is)) return true;
        return false;
    }
}
