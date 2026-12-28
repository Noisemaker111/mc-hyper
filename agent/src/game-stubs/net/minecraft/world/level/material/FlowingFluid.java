// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.material;

/** patch/SpreadPatch adds the mchyper members. */
public abstract class FlowingFluid extends Fluid {
    protected FluidState getNewLiquid(net.minecraft.world.level.Level l, net.minecraft.core.BlockPos p, net.minecraft.world.level.block.state.BlockState s) { return null; }
    public FluidState getFlowing(int amount, boolean falling) { return null; }
    public FluidState getSource(boolean falling) { return null; }
    public boolean mchyper$open$canSpreadTo(net.minecraft.world.level.BlockGetter l, net.minecraft.core.BlockPos p, net.minecraft.world.level.block.state.BlockState s, net.minecraft.core.Direction d, net.minecraft.core.BlockPos q, net.minecraft.world.level.block.state.BlockState t, FluidState there, Fluid f) { return false; }
    public FluidState mchyper$next(net.minecraft.world.level.Level l, net.minecraft.core.BlockPos p, net.minecraft.world.level.block.state.BlockState s) { return null; }
    public boolean mchyper$open$canHoldFluid(net.minecraft.world.level.BlockGetter l, net.minecraft.core.BlockPos p, net.minecraft.world.level.block.state.BlockState s, Fluid f) { return false; }
    public boolean mchyper$open$canPassThrough(net.minecraft.world.level.BlockGetter l, Fluid f, net.minecraft.core.BlockPos p, net.minecraft.world.level.block.state.BlockState s, net.minecraft.core.Direction d, net.minecraft.core.BlockPos q, net.minecraft.world.level.block.state.BlockState t, FluidState there) { return false; }
    public java.util.Map<net.minecraft.core.Direction, FluidState> mchyper$spread(net.minecraft.world.level.Level l, net.minecraft.core.BlockPos p, net.minecraft.world.level.block.state.BlockState s) { return null; }
}
