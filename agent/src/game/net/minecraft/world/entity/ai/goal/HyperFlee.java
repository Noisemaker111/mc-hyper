// What a creature may flee from. The game gathers everything alive around it, asks of each whether it can be seen, and only then whether the goal
// flees from such a thing at all. When the goal's rule accepts one class only (bridge/Rules), the others are not gathered.
package net.minecraft.world.entity.ai.goal;

import java.lang.invoke.*;
import java.util.*;
import java.util.function.Predicate;
import mchyper.bridge.*;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.entity.HyperKinds;
import net.minecraft.world.phys.AABB;

final class HyperFlee {
    private HyperFlee() {}

    private static final MethodHandles.Lookup LOOKUP = MethodHandles.lookup();
    private static final Object ANY = new Object();

    /** Whether a class of entity answers for itself whether it can be seen: the game asks that first, so it is asked. */
    private static final ClassValue<Boolean> ASK = new ClassValue<Boolean>() {
        @Override protected Boolean computeValue(Class<?> c) {
            if (!LivingEntity.class.isAssignableFrom(c)) return true;
            try { return LOOKUP.revealDirect(LOOKUP.findVirtual(c, "canBeSeenByAnyone", MethodType.methodType(boolean.class))).getDeclaringClass() != LivingEntity.class; } catch (Throwable hidden) { return true; }
        }
    };

    /** One test a rule: what it finds for each class of entity is kept by the search. */
    private static final Map<Class<?>, Map<Class<?>, HyperKinds>> KINDS = new WeakHashMap<>();

    private static synchronized Object kinds(AvoidEntityGoal<?> g, Class<?> base) {
        Class<?> only = Rules.only(g.predicateOnAvoidEntity);
        return only == null ? ANY : KINDS.computeIfAbsent(base, b -> new WeakHashMap<>()).computeIfAbsent(only, o -> new HyperKinds(base, o, ASK));
    }

    /** Stands in for {@code level.getEntitiesOfClass(type, box, all)} in {@code canUse}, whose nearest that passes the goal's conditions is all that is used. */
    @SuppressWarnings({"unchecked", "rawtypes"})
    static List near(Level l, Class type, AABB box, Predicate all, AvoidEntityGoal<?> g) {
        if (l.isClientSide || !Nears.FLEE.on() || !Nears.PART.on()) return l.getEntitiesOfClass(type, box, all);
        Object k = g.mchyper$only;
        if (k == null) g.mchyper$only = k = kinds(g, type);
        if (k == ANY) { Nears.FLEE.fallback(); return l.getEntitiesOfClass(type, box, all); }
        List got = l.getEntities((HyperKinds) k, box, all);
        if (!Nears.FLEE.sample()) return got;
        Nears.FLEE.verified();
        for (Object o : l.getEntitiesOfClass(type, box, all)) if (!got.contains(o) && g.avoidEntityTargeting.test(g.mob, (LivingEntity) o)) {
            Nears.FLEE.mismatch(g.mob.getClass().getName() + " flees from " + o.getClass().getName() + ", which was left out");
            return l.getEntitiesOfClass(type, box, all);
        }
        return got;
    }
}
