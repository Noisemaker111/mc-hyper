// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level;

import net.minecraft.world.entity.Entity;
import net.minecraft.world.phys.AABB;

/** The mchyper member is added by patch/MovePatch. */
public abstract class Level implements LevelAccessor {
    public Object mchyper$solids;
    public final boolean isClientSide = hashCode() == 0;
    public int randValue;
    public final net.minecraft.util.RandomSource random = null;
    public boolean isRaining() { return false; }
    public boolean isThundering() { return false; }
    public int getMaxBuildHeight() { return 0; }
    public GameRules getGameRules() { return null; }
    public long getGameTime() { return 0; }
    public net.minecraft.world.level.storage.LevelData getLevelData() { return null; }
    public net.minecraft.util.profiling.ProfilerFiller getProfiler() { return null; }
    public final boolean isDebug() { return false; }
    public net.minecraft.world.level.chunk.ChunkSource getChunkSource() { return null; }
    public net.minecraft.world.level.chunk.LevelChunk getChunk(int x, int z) { return null; }
    public net.minecraft.world.level.chunk.ChunkAccess getChunk(int x, int z, net.minecraft.world.level.chunk.status.ChunkStatus s, boolean make) { return null; }
    public boolean hasChunksAt(int ax, int ay, int az, int bx, int by, int bz) { return false; }
    public BlockGetter getChunkForCollisions(int x, int z) { return null; }
    public net.minecraft.world.level.border.WorldBorder getWorldBorder() { return null; }
    public java.util.stream.Stream<net.minecraft.world.level.block.state.BlockState> getBlockStatesIfLoaded(AABB b) { return null; }
    public java.util.Collection<?> getPartEntities() { return null; }
    public <T extends Entity> java.util.List<T> getEntitiesOfClass(Class<T> c, AABB b, java.util.function.Predicate<? super T> p) { return null; }
    public <T extends Entity> java.util.List<T> getEntities(net.minecraft.world.level.entity.EntityTypeTest<Entity, T> t, AABB b, java.util.function.Predicate<? super T> p) { return null; }
    public java.util.Optional<net.minecraft.core.BlockPos> findSupportingBlock(Entity e, AABB b) { return null; }
}
