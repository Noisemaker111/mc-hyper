// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level;

import net.minecraft.world.entity.Entity;
import net.minecraft.world.phys.AABB;

/** The mchyper member is added by patch/MovePatch. */
public abstract class Level implements BlockGetter {
    public Object mchyper$solids;
    public final boolean isClientSide = hashCode() == 0;
    public final boolean isDebug() { return false; }
    public BlockGetter getChunkForCollisions(int x, int z) { return null; }
    public net.minecraft.world.level.border.WorldBorder getWorldBorder() { return null; }
    public java.util.Collection<?> getPartEntities() { return null; }
    public java.util.Optional<net.minecraft.core.BlockPos> findSupportingBlock(Entity e, AABB b) { return null; }
}
