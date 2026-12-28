// Compile-time shape of the game's class; never packed.
package net.minecraft.server.level;

public class ChunkHolder {
    public net.minecraft.world.level.chunk.LevelChunk getTickingChunk() { return null; }
    public java.util.concurrent.CompletableFuture<?> getTickingChunkFuture() { return null; }
    public void broadcastChanges(net.minecraft.world.level.chunk.LevelChunk c) { }
}
