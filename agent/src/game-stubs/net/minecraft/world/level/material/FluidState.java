// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.material;

import net.minecraft.world.level.pathfinder.PathType;

public final class FluidState {
    public boolean isRandomlyTicking() { return false; }
    public void randomTick(net.minecraft.world.level.Level l, net.minecraft.core.BlockPos p, net.minecraft.util.RandomSource r) { }
    public Fluid getType() { return null; }
    public boolean isSource() { return false; }
    public int getAmount() { return 0; }
    public boolean isEmpty() { return false; }
    public boolean is(Fluid f) { return false; }
    public boolean is(net.minecraft.tags.TagKey<Fluid> t) { return false; }
    public net.neoforged.neoforge.fluids.FluidType getFluidType() { return null; }
    public PathType getAdjacentBlockPathType(net.minecraft.world.level.BlockGetter l, net.minecraft.core.BlockPos p, net.minecraft.world.entity.Mob m, PathType t) { return null; }
}
