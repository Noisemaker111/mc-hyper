// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.levelgen;

import net.minecraft.core.*;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.biome.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.level.levelgen.synth.NormalNoise;

/** patch/SurfacePatch makes these fields visible and adds the mchyper members. */
public class SurfaceSystem {
    public final BlockState defaultBlock = null;
    public final BlockState[] clayBands = null;
    public final NormalNoise clayBandsOffsetNoise = null, surfaceNoise = null, surfaceSecondaryNoise = null;
    public final PositionalRandomFactory noiseRandom = null;
    public void mchyper$buildSurface(RandomState r, BiomeManager b, Registry<Biome> all, boolean legacy, WorldGenerationContext w, ChunkAccess c, NoiseChunk n, SurfaceRules.RuleSource s) { }
    public void mchyper$before(RandomState r, BiomeManager b, Registry<Biome> all, boolean legacy, WorldGenerationContext w, ChunkAccess c, NoiseChunk n, SurfaceRules.RuleSource s, BlockPos.MutableBlockPos p,
        net.minecraft.world.level.ChunkPos at, int x0, int z0, BlockColumn col, SurfaceRules.Context k) { }
    public void mchyper$beside(RandomState r, BiomeManager b, Registry<Biome> all, boolean legacy, WorldGenerationContext w, ChunkAccess c, NoiseChunk n, SurfaceRules.RuleSource s, BlockPos.MutableBlockPos p,
        net.minecraft.world.level.ChunkPos at, int x0, int z0, BlockColumn col, SurfaceRules.Context k, SurfaceRules.SurfaceRule rule, BlockPos.MutableBlockPos q, int dx, int dz, int x, int z, int top, Holder<Biome> biome) { }
    public void mchyper$open$erodedBadlandsExtension(BlockColumn c, int x, int z, int top, LevelHeightAccessor h) { }
    public void mchyper$open$frozenOceanExtension(int least, Biome b, BlockColumn c, BlockPos.MutableBlockPos p, int x, int z, int top) { }
}
