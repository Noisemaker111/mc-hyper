// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level;

import net.minecraft.core.BlockPos;

public interface BlockGetter {
    default net.minecraft.world.level.block.state.BlockState getBlockState(BlockPos p) { return null; }
    default net.minecraft.world.level.material.FluidState getFluidState(BlockPos p) { return null; }
    default net.minecraft.world.level.block.entity.BlockEntity getBlockEntity(BlockPos p) { return null; }
    default net.minecraft.world.phys.BlockHitResult clip(ClipContext c) { return null; }
    default net.minecraft.world.phys.BlockHitResult clipWithInteractionOverride(net.minecraft.world.phys.Vec3 from, net.minecraft.world.phys.Vec3 to, BlockPos p, net.minecraft.world.phys.shapes.VoxelShape s, net.minecraft.world.level.block.state.BlockState b) { return null; }
    default int getHeight() { return 0; }
    default int getMinBuildHeight() { return 0; }
    default int getMaxBuildHeight() { return 0; }
}
