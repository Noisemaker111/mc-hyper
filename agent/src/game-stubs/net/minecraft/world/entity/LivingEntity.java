// Compile-time shape of the game's class; never packed.
package net.minecraft.world.entity;

public abstract class LivingEntity extends Entity { public boolean canBeSeenByAnyone() { return false; } public net.minecraft.world.entity.ai.Brain<?> getBrain() { return null; } }
