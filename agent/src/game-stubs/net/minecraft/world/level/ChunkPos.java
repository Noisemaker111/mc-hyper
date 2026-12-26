// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level;

public class ChunkPos {
    public int x, z;
    public long toLong() { return 0; }
    public ChunkPos(int x, int z) { this.x = x; this.z = z; }
}
