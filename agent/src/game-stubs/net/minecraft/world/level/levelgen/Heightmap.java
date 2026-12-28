// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.levelgen;

/** The mchyper member is added by patch/TickPatch. */
public class Heightmap {
    public int mchyper$row;
    public long[] getRawData() { return null; }
    public int getFirstAvailable(int x, int z) { return 0; }
    public enum Types { WORLD_SURFACE, WORLD_SURFACE_WG, MOTION_BLOCKING }
}
