// Telling neighbours of a change (CollectingNeighborUpdater). The game puts every update into a queue and takes it out again, though nearly always none is waiting: then it runs here at once.
// What it causes is queued by the game as ever, and the game's own loop works through that before the next one, so every update comes in the same order.
package net.minecraft.world.level.redstone;

import mchyper.bridge.Leaves;
import net.minecraft.core.*;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;

public final class HyperUpdates {
    private static int told; // may miss some of another level's thread: a count for the report

    /** Whether the update has run; not when others wait, or a server allows none. */
    static boolean shape(CollectingNeighborUpdater u, Direction side, BlockState by, BlockPos at, BlockPos from, int flags, int left) {
        if (u.count != 0 || u.maxChainedNeighborUpdates == 0 || !Leaves.TOLD.on()) return false;
        at = at.immutable();
        from = from.immutable();
        if ((++told & 63) == 0) Leaves.TOLD.count(64);
        u.count = 1;
        boolean more = false;
        try {
            NeighborUpdater.executeShapeUpdate(u.level, side, by, at, from, flags, left);
            more = !u.addedThisLayer.isEmpty();
        } finally { if (!more) end(u); }
        if (more) u.mchyper$open$runUpdates();
        return true;
    }

    static boolean around(CollectingNeighborUpdater u, BlockPos of, Block by, Direction not) {
        if (u.count != 0 || u.maxChainedNeighborUpdates == 0 || !Leaves.TOLD.on()) return false;
        of = of.immutable();
        if ((++told & 63) == 0) Leaves.TOLD.count(64);
        u.count = 1;
        Direction[] all = NeighborUpdater.UPDATE_ORDER;
        boolean more = false;
        try {
            for (int i = 0; i < all.length && !more; i++) {
                if (all[i] == not) continue;
                BlockPos at = of.relative(all[i]);
                NeighborUpdater.executeUpdate(u.level, u.level.getBlockState(at), at, by, of, false);
                if (more = !u.addedThisLayer.isEmpty()) {
                    Rest rest = new Rest(of, by, not, i + 1);
                    if (rest.next < all.length) u.stack.push(rest);
                }
            }
        } finally { if (!more) end(u); }
        if (more) u.mchyper$open$runUpdates();
        return true;
    }

    private static void end(CollectingNeighborUpdater u) {
        if (!u.addedThisLayer.isEmpty()) u.addedThisLayer.clear(); // an update failed
        u.count = 0;
    }

    /** The neighbours still to be told once what the last one caused is done. */
    private static final class Rest implements CollectingNeighborUpdater.NeighborUpdates {
        private final BlockPos of;
        private final Block by;
        private final Direction not;
        int next;

        Rest(BlockPos of, Block by, Direction not, int next) {
            this.of = of;
            this.by = by;
            this.not = not;
            this.next = next;
            skip();
        }

        private void skip() { if (next < NeighborUpdater.UPDATE_ORDER.length && NeighborUpdater.UPDATE_ORDER[next] == not) next++; }

        @Override public boolean runNext(Level l) {
            BlockPos at = of.relative(NeighborUpdater.UPDATE_ORDER[next++]);
            NeighborUpdater.executeUpdate(l, l.getBlockState(at), at, by, of, false);
            skip();
            return next < NeighborUpdater.UPDATE_ORDER.length;
        }
    }
}
