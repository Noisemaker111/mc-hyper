// The entities of one class that are also of another, as a search asks for them; and those whose class must be asked in the game's own way.
package net.minecraft.world.level.entity;

import java.lang.invoke.*;
import java.util.*;
import mchyper.bridge.Rules;
import net.minecraft.world.entity.*;

public final class HyperKinds implements EntityTypeTest<Entity, Entity> {
    private static final MethodHandles.Lookup LOOKUP = MethodHandles.lookup();

    /** Whether a class of entity answers for itself whether it can be seen: the game asks that before a goal's rule, so it is asked. */
    private static final ClassValue<Boolean> ASK = new ClassValue<Boolean>() {
        @Override protected Boolean computeValue(Class<?> c) {
            if (!LivingEntity.class.isAssignableFrom(c)) return true;
            try { return LOOKUP.revealDirect(LOOKUP.findVirtual(c, "canBeSeenByAnyone", MethodType.methodType(boolean.class))).getDeclaringClass() != LivingEntity.class; } catch (Throwable hidden) { return true; }
        }
    };

    /** One test a rule: what it finds for each class of entity is kept by the search. */
    private static final Map<Class<?>, Map<Class<?>, HyperKinds>> KINDS = new WeakHashMap<>();

    final Class<?> base, only;

    private HyperKinds(Class<?> base, Class<?> only) { this.base = base; this.only = only; }

    /** Those of {@code base} that {@code rule} can accept, or null when that is not known. */
    public static synchronized HyperKinds of(Class<?> base, Object rule) {
        Class<?> only = Rules.only(rule);
        return only == null ? null : KINDS.computeIfAbsent(base, b -> new WeakHashMap<>()).computeIfAbsent(only, o -> new HyperKinds(base, o));
    }

    boolean takes(Class<?> c) { return base.isAssignableFrom(c) && (only.isAssignableFrom(c) || ASK.get(c)); }

    @Override public Entity tryCast(Entity e) { return takes(e.getClass()) ? e : null; }

    @SuppressWarnings("unchecked")
    @Override public Class<? extends Entity> getBaseClass() { return (Class<? extends Entity>) base; }
}
