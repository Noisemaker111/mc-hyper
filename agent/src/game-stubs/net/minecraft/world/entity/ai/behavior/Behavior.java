// Compile-time shape of the game's class; never packed.
package net.minecraft.world.entity.ai.behavior;

import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.entity.LivingEntity;

/** patch/MindPatch makes the fields visible and adds those with a dollar. */
public abstract class Behavior<E extends LivingEntity> implements BehaviorControl<E> {
    public enum Status { STOPPED, RUNNING }
    public java.util.Map<net.minecraft.world.entity.ai.memory.MemoryModuleType<?>, net.minecraft.world.entity.ai.memory.MemoryStatus> entryCondition;
    public Object mchyper$mind;
    public int mchyper$row;
    public Behavior.Status getStatus() { return null; }
    public final boolean tryStart(ServerLevel l, E e, long t) { return false; }
    public final void tickOrStop(ServerLevel l, E e, long t) { }
    public final void doStop(ServerLevel l, E e, long t) { }
}
