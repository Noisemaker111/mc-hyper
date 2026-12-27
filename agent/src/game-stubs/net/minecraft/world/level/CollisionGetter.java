// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level;

public interface CollisionGetter extends BlockGetter { BlockGetter getChunkForCollisions(int x, int z); default boolean noCollision(net.minecraft.world.entity.Entity e, net.minecraft.world.phys.AABB b) { return true; }
    default java.util.List<net.minecraft.world.phys.shapes.VoxelShape> getEntityCollisions(net.minecraft.world.entity.Entity e, net.minecraft.world.phys.AABB b) { return null; }
    /** The game's is private; patch/MovePatch opens it. */
    default net.minecraft.world.phys.shapes.VoxelShape borderCollision(net.minecraft.world.entity.Entity e, net.minecraft.world.phys.AABB b) { return null; }
    /** Added by patch/MovePatch. */
    default boolean mchyper$noCollision(net.minecraft.world.entity.Entity e, net.minecraft.world.phys.AABB b) { return true; }
}
