// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.levelgen.placement;

public abstract class RepeatingPlacement extends PlacementModifier {
    protected abstract int count(net.minecraft.util.RandomSource r, net.minecraft.core.BlockPos p);
}
