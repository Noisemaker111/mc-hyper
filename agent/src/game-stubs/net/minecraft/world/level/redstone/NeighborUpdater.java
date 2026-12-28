// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.redstone;

import net.minecraft.core.*;
import net.minecraft.world.level.*;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;

public interface NeighborUpdater {
    Direction[] UPDATE_ORDER = {};
    static void executeShapeUpdate(LevelAccessor l, Direction d, BlockState s, BlockPos p, BlockPos from, int flags, int left) { }
    static void executeUpdate(Level l, BlockState s, BlockPos p, Block by, BlockPos from, boolean moved) { }
}
