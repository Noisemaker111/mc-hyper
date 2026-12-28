// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.chunk;

public class LevelChunkSection {
    public LevelChunkSection(PalettedContainer<net.minecraft.world.level.block.state.BlockState> states, PalettedContainerRO<net.minecraft.core.Holder<net.minecraft.world.level.biome.Biome>> biomes) { }
    public PalettedContainerRO<net.minecraft.core.Holder<net.minecraft.world.level.biome.Biome>> getBiomes() { return null; }
    public net.minecraft.world.level.block.state.BlockState setBlockState(int x, int y, int z, net.minecraft.world.level.block.state.BlockState s, boolean lock) { return null; }
    public boolean hasOnlyAir() { return false; }
    public boolean isRandomlyTicking() { return false; }
    public PalettedContainer<net.minecraft.world.level.block.state.BlockState> getStates() { return null; }
    public net.minecraft.world.level.block.state.BlockState getBlockState(int x, int y, int z) { return null; }
}
