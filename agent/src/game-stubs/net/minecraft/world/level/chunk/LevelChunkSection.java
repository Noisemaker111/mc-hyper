// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.chunk;

/** patch/SurfacePatch makes the counts visible. */
public class LevelChunkSection {
    public short nonEmptyBlockCount, tickingBlockCount, tickingFluidCount;
    public LevelChunkSection(PalettedContainer<net.minecraft.world.level.block.state.BlockState> s, PalettedContainerRO<net.minecraft.core.Holder<net.minecraft.world.level.biome.Biome>> b) { }
    public LevelChunkSection(net.minecraft.core.Registry<net.minecraft.world.level.biome.Biome> r) { }
    public PalettedContainerRO<net.minecraft.core.Holder<net.minecraft.world.level.biome.Biome>> getBiomes() { return null; }
    public net.minecraft.core.Holder<net.minecraft.world.level.biome.Biome> getNoiseBiome(int x, int y, int z) { return null; }
    public net.minecraft.world.level.block.state.BlockState setBlockState(int x, int y, int z, net.minecraft.world.level.block.state.BlockState s) { return null; }
    public net.minecraft.world.level.block.state.BlockState setBlockState(int x, int y, int z, net.minecraft.world.level.block.state.BlockState s, boolean locks) { return null; }
    public boolean hasOnlyAir() { return false; }
    public boolean isRandomlyTicking() { return false; }
    public PalettedContainer<net.minecraft.world.level.block.state.BlockState> getStates() { return null; }
    public net.minecraft.world.level.block.state.BlockState getBlockState(int x, int y, int z) { return null; }
}
