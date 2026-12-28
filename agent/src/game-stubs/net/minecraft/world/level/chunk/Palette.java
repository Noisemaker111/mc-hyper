// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.chunk;

public interface Palette<T> { T valueFor(int id); int getSize(); int idFor(T t); }
