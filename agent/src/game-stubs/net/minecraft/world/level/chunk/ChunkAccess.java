// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.chunk;

import net.minecraft.world.level.levelgen.Heightmap;

/** The mchyper member is added by patch/TickPatch. */
public abstract class ChunkAccess implements net.minecraft.world.level.BlockGetter {
    public int mchyper$row;
    public net.minecraft.world.level.ChunkPos getPos() { return null; }
    public boolean isUpgrading() { return false; }
    public LevelChunkSection[] getSections() { return null; }
    public int getHeight(Heightmap.Types t, int x, int z) { return 0; }
    public Heightmap getOrCreateHeightmapUnprimed(Heightmap.Types t) { return null; }
    public void incrementInhabitedTime(long by) { }
}
