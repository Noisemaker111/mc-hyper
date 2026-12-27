// Compile-time shape of the game's class; never packed.
package net.minecraft.world.entity;

public interface Leashable {
    final class LeashData {}
    LeashData getLeashData();
}
