// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.levelgen.placement;

public class PlacementContext {
    public net.minecraft.world.level.WorldGenLevel getLevel() { return null; }
    public int getHeight(net.minecraft.world.level.levelgen.Heightmap.Types t, int x, int z) { return 0; }
    public int getMinBuildHeight() { return 0; }
    public net.minecraft.world.level.chunk.ChunkGenerator generator() { return null; }
}
