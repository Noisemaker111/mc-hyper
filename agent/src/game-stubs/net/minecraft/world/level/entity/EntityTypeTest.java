// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.entity;

public interface EntityTypeTest<B, T extends B> {
    T tryCast(B b);
    Class<? extends B> getBaseClass();
}
