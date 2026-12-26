// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.border;

public class WorldBorder {
    public double getMinX() { return 0; }
    public double getMaxX() { return 0; }
    public double getMinZ() { return 0; }
    public double getMaxZ() { return 0; }
    public boolean isWithinBounds(net.minecraft.world.level.ChunkPos p) { return false; }
    public double getDistanceToBorder(net.minecraft.world.entity.Entity e) { return 0; }
}
