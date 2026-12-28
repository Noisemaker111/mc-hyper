// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.biome;

import net.minecraft.core.*;

/** patch/SurfacePatch makes both fields visible. */
public class BiomeManager {
    public final NoiseBiomeSource noiseBiomeSource = null;
    public final long biomeZoomSeed = hashCode();
    public Holder<Biome> getBiome(BlockPos p) { return null; }
    public interface NoiseBiomeSource { Holder<Biome> getNoiseBiome(int x, int y, int z); }
}
