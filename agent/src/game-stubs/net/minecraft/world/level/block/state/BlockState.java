// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.block.state;

import net.minecraft.core.BlockPos;
import net.minecraft.world.level.BlockGetter;
import net.minecraft.world.level.pathfinder.PathType;
import net.minecraft.world.phys.shapes.*;

public class BlockState extends BlockBehaviour.BlockStateBase {
    public static final com.mojang.serialization.Codec<BlockState> CODEC = null;
    public boolean isRandomlyTicking() { return false; }
    public boolean canOcclude() { return false; }
    public VoxelShape getFaceOcclusionShape(BlockGetter l, BlockPos p, net.minecraft.core.Direction d) { return null; }
    public boolean blocksMotion() { return false; }
    public boolean isSolid() { return false; }
    public boolean isAir() { return false; }
    public boolean canBeReplaced() { return false; }
    public boolean isFaceSturdy(BlockGetter l, BlockPos p, net.minecraft.core.Direction d) { return false; }
    public boolean isRedstoneConductor(BlockGetter l, BlockPos p) { return false; }
    public boolean isCollisionShapeFullBlock(BlockGetter l, BlockPos p) { return false; }
    public void randomTick(net.minecraft.server.level.ServerLevel l, BlockPos p, net.minecraft.util.RandomSource r) { }
    public VoxelShape getCollisionShape(BlockGetter l, BlockPos p, CollisionContext c) { return null; }
    public VoxelShape getCollisionShape(BlockGetter l, BlockPos p) { return null; }
    public net.minecraft.world.level.material.FluidState getFluidState() { return null; }
    public boolean is(net.minecraft.tags.TagKey<net.minecraft.world.level.block.Block> t) { return false; }
    public boolean is(net.minecraft.world.level.block.Block b) { return false; }
    public net.minecraft.world.level.block.Block getBlock() { return null; }
    public PathType getAdjacentBlockPathType(BlockGetter l, BlockPos p, net.minecraft.world.entity.Mob m, PathType t) { return null; }
}
