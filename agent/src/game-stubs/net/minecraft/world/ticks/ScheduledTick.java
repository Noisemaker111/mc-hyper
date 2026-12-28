// Compile-time shape of the game's class; never packed.
package net.minecraft.world.ticks;

public final class ScheduledTick<T> {
    public T type() { return null; }
    public net.minecraft.core.BlockPos pos() { return null; }
    public long triggerTick() { return 0; }
    public TickPriority priority() { return null; }
    public long subTickOrder() { return 0; }
}
