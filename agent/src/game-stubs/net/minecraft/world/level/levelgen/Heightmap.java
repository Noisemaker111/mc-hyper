// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.levelgen;

/** The mchyper member is added by patch/TickPatch. */
public class Heightmap {
    public int mchyper$row;
    public Heightmap(net.minecraft.world.level.chunk.ChunkAccess c, Types t) { }
    public int getFirstAvailable(int x, int z) { return 0; }
    public boolean update(int x, int y, int z, net.minecraft.world.level.block.state.BlockState s) { return false; }
    public long[] getRawData() { return null; }
    public enum Types {
        WORLD_SURFACE_WG, WORLD_SURFACE, OCEAN_FLOOR_WG, MOTION_BLOCKING;
        public java.util.function.Predicate<net.minecraft.world.level.block.state.BlockState> isOpaque() { return null; }
    }
}
