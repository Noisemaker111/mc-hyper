// Compile-time shape of the game's class; never packed.
package net.minecraft.server.level;

public interface ChunkTrackingView {
    ChunkTrackingView EMPTY = new Positioned();
    final class Positioned implements ChunkTrackingView {
        public net.minecraft.world.level.ChunkPos center() { return null; }
        public int viewDistance() { return 0; }
    }
}
