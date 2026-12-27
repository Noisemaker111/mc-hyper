// Compile-time shape of the game's class; never packed.
package net.neoforged.neoforge.event;

import net.minecraft.util.random.WeightedRandomList;
import net.minecraft.world.level.biome.MobSpawnSettings.SpawnerData;

public class EventHooks {
    public static WeightedRandomList<SpawnerData> getPotentialSpawns(net.minecraft.world.level.LevelAccessor l, net.minecraft.world.entity.MobCategory c, net.minecraft.core.BlockPos p, WeightedRandomList<SpawnerData> was) { return null; }
}
