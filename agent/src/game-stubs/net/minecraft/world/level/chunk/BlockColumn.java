// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.chunk;

import net.minecraft.world.level.block.state.BlockState;

public interface BlockColumn { BlockState getBlock(int y); void setBlock(int y, BlockState s); }
