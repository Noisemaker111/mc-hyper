// Compile-time shape of the game's class; never packed.
package net.minecraft.world.entity;

public interface SpawnPlacementType { boolean isSpawnPositionOk(net.minecraft.world.level.LevelReader l, net.minecraft.core.BlockPos p, EntityType<?> t); }
