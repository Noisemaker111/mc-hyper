// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.levelgen;

import net.minecraft.resources.*;
import net.minecraft.world.level.levelgen.synth.NormalNoise;

public final class RandomState {
    public NormalNoise getOrCreateNoise(ResourceKey<NormalNoise.NoiseParameters> k) { return null; }
    public PositionalRandomFactory getOrCreateRandomFactory(ResourceLocation l) { return null; }
}
