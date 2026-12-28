// Compile-time shape of the game's class; never packed.
package net.minecraft.world.phys.shapes;

public interface CollisionContext { static CollisionContext of(net.minecraft.world.entity.Entity e) { return null; } static CollisionContext empty() { return null; } }
