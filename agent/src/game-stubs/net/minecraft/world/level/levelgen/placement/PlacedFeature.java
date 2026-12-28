// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.levelgen.placement;

public abstract class PlacedFeature {
    public abstract java.util.List<PlacementModifier> placement();
    public abstract net.minecraft.core.Holder<net.minecraft.world.level.levelgen.feature.ConfiguredFeature<?, ?>> feature();
}
