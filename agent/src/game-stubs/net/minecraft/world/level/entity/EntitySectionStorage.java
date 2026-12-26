// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.entity;

import net.minecraft.util.AbortableIterationConsumer;
import net.minecraft.world.phys.AABB;

/** Its map is made public, and the mchyper members added, by patch/NearPatch. */
public class EntitySectionStorage<T> {
    public Object mchyper$near;
    public final it.unimi.dsi.fastutil.longs.Long2ObjectMap<EntitySection<T>> sections = null;
    public void mchyper$inBox(AABB b, AbortableIterationConsumer<T> c) { }
    public <U extends T> void mchyper$ofType(EntityTypeTest<T, U> t, AABB b, AbortableIterationConsumer<U> c) { }
}
