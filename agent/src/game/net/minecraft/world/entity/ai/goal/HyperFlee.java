// What a creature may flee from. The game gathers everything alive around it, asks of each whether it can be seen, and only then whether the goal
// flees from such a thing at all. When the goal's rule accepts one class only (bridge/Rules), the others are not gathered.
package net.minecraft.world.entity.ai.goal;

import java.util.*;
import java.util.function.Predicate;
import mchyper.bridge.*;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.entity.HyperKinds;
import net.minecraft.world.phys.AABB;

final class HyperFlee {
    private HyperFlee() {}

    private static final Object ANY = new Object();

    /** Stands in for {@code level.getEntitiesOfClass(type, box, all)} in {@code canUse}, whose nearest that passes the goal's conditions is all that is used. */
    @SuppressWarnings({"unchecked", "rawtypes"})
    static List near(Level l, Class type, AABB box, Predicate all, AvoidEntityGoal<?> g) {
        if (l.isClientSide || !Nears.FLEE.on() || !Nears.PART.on()) return l.getEntitiesOfClass(type, box, all);
        Object k = g.mchyper$only;
        if (k == null) g.mchyper$only = k = (k = HyperKinds.of(type, g.predicateOnAvoidEntity)) == null ? ANY : k;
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
