// Compile-time shape of the game's class; never packed.
package net.minecraft.server.level;

/** patch/LandPatch adds the mchyper member and opens the step. */
public abstract class WorldGenRegion implements net.minecraft.world.level.WorldGenLevel, net.minecraft.world.level.LevelAccessor, net.minecraft.world.level.biome.BiomeManager.NoiseBiomeSource {
    public Object mchyper$land;
    public net.minecraft.world.level.chunk.status.ChunkStep generatingStep;
    public net.minecraft.world.level.chunk.ChunkAccess center;
    public boolean ensureCanWrite(net.minecraft.core.BlockPos p) { return false; }
    public net.minecraft.world.level.ChunkPos getCenter() { return null; }
    public net.minecraft.world.level.chunk.ChunkAccess getChunk(int x, int z, net.minecraft.world.level.chunk.status.ChunkStatus s, boolean need) { return null; }
    public net.minecraft.world.level.block.state.BlockState getBlockState(net.minecraft.core.BlockPos p) { return null; }
}
