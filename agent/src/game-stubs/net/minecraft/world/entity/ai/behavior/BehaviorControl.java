// Compile-time shape of the game's class; never packed.
package net.minecraft.world.entity.ai.behavior;

import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.entity.LivingEntity;

public interface BehaviorControl<E extends LivingEntity> {
    Behavior.Status getStatus();
    boolean tryStart(ServerLevel l, E e, long t);
    void tickOrStop(ServerLevel l, E e, long t);
    void doStop(ServerLevel l, E e, long t);
}
