// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level;

public interface BlockGetter { default net.minecraft.world.level.block.state.BlockState getBlockState(net.minecraft.core.BlockPos p) { return null; } }
