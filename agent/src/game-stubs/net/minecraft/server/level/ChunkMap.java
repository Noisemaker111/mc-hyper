// Compile-time shape of the game's class; never packed.
package net.minecraft.server.level;

/** patch/SweepPatch adds mchyper$sweep and makes the private fields visible to this package, patch/TickPatch the last two. */
public class ChunkMap {
    public Object mchyper$sweep;
    public final it.unimi.dsi.fastutil.ints.Int2ObjectMap<TrackedEntity> entityMap = null;
    final ServerLevel level = null;
    public it.unimi.dsi.fastutil.longs.Long2ObjectLinkedOpenHashMap<ChunkHolder> visibleChunkMap;
    public final PlayerMap playerMap = null;
    Iterable<ChunkHolder> getChunks() { return null; }
    boolean anyPlayerCloseEnoughForSpawning(net.minecraft.world.level.ChunkPos p) { return false; }
    int getPlayerViewDistance(ServerPlayer p) { return 0; }
    class TrackedEntity {
        public int mchyper$row;
        final net.minecraft.world.entity.Entity entity = null;
        public int range;
        public final java.util.Set<Object> seenBy = null;
    }
}
