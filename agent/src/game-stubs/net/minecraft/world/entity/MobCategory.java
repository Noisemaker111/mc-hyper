// Compile-time shape of the game's class; never packed.
package net.minecraft.world.entity;

public enum MobCategory {
    ;
    public int getMaxInstancesPerChunk() { return 0; }
    public boolean isFriendly() { return false; }
    public boolean isPersistent() { return false; }
}
