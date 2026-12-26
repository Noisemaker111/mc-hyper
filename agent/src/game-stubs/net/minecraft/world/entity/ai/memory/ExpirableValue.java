// Compile-time shape of the game's class; never packed.
package net.minecraft.world.entity.ai.memory;

public class ExpirableValue<T> {
    public void tick() { }
    public boolean hasExpired() { return false; }
    public boolean canExpire() { return false; }
}
