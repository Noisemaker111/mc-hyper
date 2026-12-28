// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.levelgen.placement;

public abstract class PlacementFilter extends PlacementModifier {
    protected abstract boolean shouldPlace(PlacementContext in, net.minecraft.util.RandomSource r, net.minecraft.core.BlockPos p);
}
