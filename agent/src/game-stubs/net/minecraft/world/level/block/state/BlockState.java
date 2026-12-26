// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.block.state;

import net.minecraft.core.BlockPos;
import net.minecraft.world.level.BlockGetter;
import net.minecraft.world.level.pathfinder.PathType;
import net.minecraft.world.phys.shapes.*;

public class BlockState {
    public VoxelShape getCollisionShape(BlockGetter l, BlockPos p, CollisionContext c) { return null; }
    public VoxelShape getCollisionShape(BlockGetter l, BlockPos p) { return null; }
    public net.minecraft.world.level.material.FluidState getFluidState() { return null; }
    public boolean is(net.minecraft.tags.TagKey<net.minecraft.world.level.block.Block> t) { return false; }
    public boolean is(net.minecraft.world.level.block.Block b) { return false; }
    public net.minecraft.world.level.block.Block getBlock() { return null; }
    public PathType getAdjacentBlockPathType(BlockGetter l, BlockPos p, net.minecraft.world.entity.Mob m, PathType t) { return null; }
}
