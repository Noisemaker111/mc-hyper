// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.levelgen.placement;

public abstract class PlacementModifier {
    public abstract java.util.stream.Stream<net.minecraft.core.BlockPos> getPositions(PlacementContext in, net.minecraft.util.RandomSource r, net.minecraft.core.BlockPos p);
}
