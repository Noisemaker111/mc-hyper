// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level;

public interface CollisionGetter extends BlockGetter { BlockGetter getChunkForCollisions(int x, int z); default boolean noCollision(net.minecraft.world.entity.Entity e, net.minecraft.world.phys.AABB b) { return true; } }
