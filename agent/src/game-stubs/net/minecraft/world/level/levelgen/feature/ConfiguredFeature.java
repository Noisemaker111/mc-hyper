// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.levelgen.feature;

public abstract class ConfiguredFeature<C, F> {
    public boolean place(net.minecraft.world.level.WorldGenLevel l, net.minecraft.world.level.chunk.ChunkGenerator g, net.minecraft.util.RandomSource r, net.minecraft.core.BlockPos p) { return false; }
}
