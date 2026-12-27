// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level;

public interface LevelReader extends BlockAndTintGetter, CollisionGetter { default int getSkyDarken() { return 0; } }
