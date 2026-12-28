// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.chunk;

import net.minecraft.world.level.levelgen.Heightmap;

/** The mchyper member is added by patch/TickPatch. */
public abstract class ChunkAccess implements net.minecraft.world.level.BlockGetter, net.minecraft.world.level.LevelHeightAccessor {
    public net.minecraft.world.level.block.state.BlockState setBlockState(net.minecraft.core.BlockPos p, net.minecraft.world.level.block.state.BlockState s, boolean moving) { return null; }
    public int getMinSection() { return 0; }
    public int getMaxSection() { return 0; }
    public void markPosForPostprocessing(net.minecraft.core.BlockPos p) { }
    public it.unimi.dsi.fastutil.shorts.ShortList[] getPostProcessing() { return null; }
    public net.minecraft.world.level.LevelHeightAccessor getHeightAccessorForGeneration() { return null; }
    public int getMinBuildHeight() { return 0; }
    public int getHeight() { return 0; }
    public java.util.Collection<java.util.Map.Entry<Heightmap.Types, Heightmap>> getHeightmaps() { return null; }
    public int mchyper$row;
    public net.minecraft.world.level.ChunkPos getPos() { return null; }
    public boolean isUpgrading() { return false; }
    public LevelChunkSection[] getSections() { return null; }
    public LevelChunkSection getSection(int at) { return null; }
    public int getSectionIndex(int y) { return 0; }
    public static it.unimi.dsi.fastutil.shorts.ShortList getOrCreateOffsetList(it.unimi.dsi.fastutil.shorts.ShortList[] of, int at) { return null; }
    public int getHeight(Heightmap.Types t, int x, int z) { return 0; }
    public Heightmap getOrCreateHeightmapUnprimed(Heightmap.Types t) { return null; }
    public void incrementInhabitedTime(long by) { }
}
