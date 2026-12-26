// Compile-time shape of the game's class; never packed.
package net.minecraft.server.level;

public abstract class DistanceManager {
    public int getNaturalSpawnChunkCount() { return 0; }
    public boolean hasPlayersNearby(long at) { return false; }
    public boolean shouldForceTicks(long at) { return false; }
}
