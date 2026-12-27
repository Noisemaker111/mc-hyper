// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level;

import net.minecraft.core.BlockPos;
import net.minecraft.world.entity.*;
import net.minecraft.world.level.chunk.*;

/** patch/TickPatch adds the mchyper members and makes the private ones visible, patch/SpawnPatch adds the last two. */
public final class NaturalSpawner {
    public static final int MAGIC_NUMBER = Integer.getInteger("");
    public static final MobCategory[] SPAWNING_CATEGORIES = null;
    public static SpawnState createState(int chunks, Iterable<Entity> all, ChunkGetter from, LocalMobCapCalculator near) { return null; }
    public static void spawnCategoryForChunk(MobCategory c, net.minecraft.server.level.ServerLevel l, LevelChunk k, SpawnPredicate may, AfterSpawnCallback then) { }
    public static boolean mchyper$open$canSpawnMobAt(net.minecraft.server.level.ServerLevel l, StructureManager s, ChunkGenerator g, MobCategory c, net.minecraft.world.level.biome.MobSpawnSettings.SpawnerData d, BlockPos p) { return false; }
    public static net.minecraft.util.random.WeightedRandomList<net.minecraft.world.level.biome.MobSpawnSettings.SpawnerData> mchyper$open$mobsAt(net.minecraft.server.level.ServerLevel l, StructureManager s, ChunkGenerator g, MobCategory c, BlockPos p, net.minecraft.core.Holder<net.minecraft.world.level.biome.Biome> b) { return null; }
    public interface ChunkGetter { void query(long at, java.util.function.Consumer<LevelChunk> to); }
    public interface SpawnPredicate { boolean test(EntityType<?> t, BlockPos p, ChunkAccess c); }
    public interface AfterSpawnCallback { void run(Mob m, ChunkAccess c); }
    public static class SpawnState {
        public final int spawnableChunkCount = hashCode();
        public final it.unimi.dsi.fastutil.objects.Object2IntOpenHashMap<MobCategory> mobCategoryCounts = null;
        public final LocalMobCapCalculator localMobCapCalculator = null;
        public boolean mchyper$may(EntityType<?> t, BlockPos p, ChunkAccess c) { return false; }
        public void mchyper$spawned(Mob m, ChunkAccess c) { }
        public boolean mchyper$open$canSpawnForCategory(MobCategory c, ChunkPos p) { return false; }
    }
}
