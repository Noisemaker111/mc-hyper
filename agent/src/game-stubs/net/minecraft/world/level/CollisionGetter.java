// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level;

public interface CollisionGetter extends BlockGetter { BlockGetter getChunkForCollisions(int x, int z); }
