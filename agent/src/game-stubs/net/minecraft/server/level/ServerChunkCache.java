// Compile-time shape of the game's class; never packed.
package net.minecraft.server.level;

/** patch/TickPatch adds the mchyper members and makes the private ones visible. */
public class ServerChunkCache {
    public Object mchyper$tick;
    public final ServerLevel level = null;
    public final ChunkMap chunkMap = null;
    public final DistanceManager distanceManager = null;
    public long lastInhabitedUpdate;
    public boolean spawnEnemies, spawnFriendlies;
    public net.minecraft.world.level.NaturalSpawner.SpawnState lastSpawnState;
    public void mchyper$full(long at, java.util.function.Consumer<net.minecraft.world.level.chunk.LevelChunk> to) { }
}
