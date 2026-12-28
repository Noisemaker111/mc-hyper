// What a creature may attack. The game gathers everything of a kind around it, asks of each whether it can be seen, and only then the goal's own rule. When
// that rule accepts one class only (bridge/Rules), the others are not gathered, as in HyperFlee.
package net.minecraft.world.entity.ai.goal.target;

import java.util.*;
import java.util.function.Predicate;
import mchyper.bridge.*;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.entity.HyperKinds;
import net.minecraft.world.phys.AABB;

final class HyperTargets {
    private HyperTargets() {}

    /** Stands in for {@code level.getEntitiesOfClass(type, box, all)} in {@code findTarget}, whose nearest that passes the goal's conditions is all that is used. */
    @SuppressWarnings({"unchecked", "rawtypes"})
    static List near(Level l, Class type, AABB box, Predicate all, NearestAttackableTargetGoal<?> g) {
        Predicate<LivingEntity> rule = g.targetConditions.selector;
        if (rule == null || l.isClientSide || !Goals.TARGET.on()) return l.getEntitiesOfClass(type, box, all);
        if (g.mchyper$rule != rule) { g.mchyper$kinds = HyperKinds.of(type, rule); g.mchyper$rule = rule; }
        HyperKinds k = (HyperKinds) g.mchyper$kinds; // the rest of the search was compared with the game's for the flee search
        if (k == null || !Nears.PART.on() || !Nears.FLEE.on()) { Goals.TARGET.fallback(); return l.getEntitiesOfClass(type, box, all); }
        List got = l.getEntities(k, box, all);
        if (!Goals.TARGET.sample()) return got;
        List own = l.getEntitiesOfClass(type, box, all);
        int i = 0;
        for (Object o : own) {
            if (i < got.size() && got.get(i) == o) { i++; continue; }
            LivingEntity e = (LivingEntity) o;
            if (!e.canBeSeenByAnyone() || !rule.test(e)) continue;
            Goals.TARGET.mismatch("a " + e.getClass().getName() + " its rule accepts was left out");
            return own;
        }
        if (i != got.size()) { Goals.TARGET.mismatch("others found, or in another order"); return own; }
        Goals.TARGET.verified();
        return got;
    }
}
