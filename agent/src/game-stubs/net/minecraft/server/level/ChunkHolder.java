// Compile-time shape of the game's class; never packed.
package net.minecraft.server.level;

/** patch/IdlePatch adds the mchyper member and makes the fields visible. */
public class ChunkHolder {
    public int mchyper$row;
    public boolean hasChangedSections;
    public final java.util.BitSet skyChangedLightSectionFilter = null, blockChangedLightSectionFilter = null;
    public net.minecraft.world.level.chunk.LevelChunk getTickingChunk() { return null; }
    public java.util.concurrent.CompletableFuture<?> getTickingChunkFuture() { return null; }
    public void broadcastChanges(net.minecraft.world.level.chunk.LevelChunk c) { }
}
