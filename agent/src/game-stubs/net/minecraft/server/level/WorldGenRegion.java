// Compile-time shape of the game's class; never packed.
package net.minecraft.server.level;

public abstract class WorldGenRegion implements net.minecraft.world.level.biome.BiomeManager.NoiseBiomeSource {
    public net.minecraft.world.level.chunk.ChunkAccess getChunk(int x, int z, net.minecraft.world.level.chunk.status.ChunkStatus s, boolean must) { return null; }
}
