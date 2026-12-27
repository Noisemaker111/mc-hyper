// Compile-time shape of the game's class; never packed.
package net.minecraft.world.entity;

public abstract class Mob extends LivingEntity { public boolean hasRestriction() { return false; } public boolean isWithinRestriction(net.minecraft.core.BlockPos p) { return true; } public float getPathfindingMalus(net.minecraft.world.level.pathfinder.PathType t) { return 0; } }
