// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.chunk;

public class LevelChunk implements net.minecraft.world.level.BlockGetter {
    public LevelChunkSection[] getSections() { return null; }
    public int getMinBuildHeight() { return 0; }
}
