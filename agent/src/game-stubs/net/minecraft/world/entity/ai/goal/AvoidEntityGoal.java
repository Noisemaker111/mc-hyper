// Compile-time shape of the game's class; never packed.
package net.minecraft.world.entity.ai.goal;

/** Two fields are made public, and the mchyper member added, by patch/FleePatch. */
public class AvoidEntityGoal<T extends net.minecraft.world.entity.LivingEntity> {
    public Object mchyper$only;
    protected final net.minecraft.world.entity.PathfinderMob mob = null;
    public final java.util.function.Predicate<net.minecraft.world.entity.LivingEntity> predicateOnAvoidEntity = null;
    public final net.minecraft.world.entity.ai.targeting.TargetingConditions avoidEntityTargeting = null;
}
