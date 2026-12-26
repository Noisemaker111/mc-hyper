// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.pathfinder;

public enum PathType { OPEN, DAMAGE_OTHER, DAMAGE_FIRE, LAVA, WATER, DAMAGE_CAUTIOUS, DANGER_OTHER, DANGER_FIRE, WATER_BORDER; public float getMalus() { return 0; } }
