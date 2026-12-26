// Compile-time shape of the game's class; never packed.
package net.minecraft.server.level;

import net.minecraft.world.level.chunk.LevelChunk;

/** patch/TickPatch makes the entity manager visible. */
public class ServerLevel extends net.minecraft.world.level.Level {
    public net.minecraft.server.MinecraftServer getServer() { return null; }
    public net.minecraft.world.TickRateManager tickRateManager() { return null; }
    public Iterable<net.minecraft.world.entity.Entity> getAllEntities() { return null; }
    public void tickChunk(LevelChunk c, int speed) { }
    public void tickPrecipitation(net.minecraft.core.BlockPos p) { }
    public void tickCustomSpawners(boolean enemies, boolean friendlies) { }
    public boolean isNaturalSpawningAllowed(net.minecraft.world.level.ChunkPos p) { return false; }
    public boolean shouldTickBlocksAt(long at) { return false; }
}
