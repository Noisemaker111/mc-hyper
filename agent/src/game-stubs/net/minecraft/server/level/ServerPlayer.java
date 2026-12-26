// Compile-time shape of the game's class; never packed.
package net.minecraft.server.level;

public class ServerPlayer extends net.minecraft.world.entity.Entity {
    public net.minecraft.server.network.ServerGamePacketListenerImpl connection;
    public boolean isSpectator() { return false; }
    public ChunkTrackingView getChunkTrackingView() { return null; }
}
