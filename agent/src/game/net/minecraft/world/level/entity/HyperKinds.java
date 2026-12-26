// The entities of one class that are also of another, as a search asks for them; and those whose class must be asked in the game's own way.
package net.minecraft.world.level.entity;

import net.minecraft.world.entity.Entity;

public final class HyperKinds implements EntityTypeTest<Entity, Entity> {
    final Class<?> base, only;
    final ClassValue<Boolean> ask;

    /** {@code ask} says of a class of entity that it is wanted whether or not it is of {@code only}. */
    public HyperKinds(Class<?> base, Class<?> only, ClassValue<Boolean> ask) { this.base = base; this.only = only; this.ask = ask; }

    boolean takes(Class<?> c) { return base.isAssignableFrom(c) && (only.isAssignableFrom(c) || ask.get(c)); }

    @Override public Entity tryCast(Entity e) { return takes(e.getClass()) ? e : null; }

    @SuppressWarnings("unchecked")
    @Override public Class<? extends Entity> getBaseClass() { return (Class<? extends Entity>) base; }
}
