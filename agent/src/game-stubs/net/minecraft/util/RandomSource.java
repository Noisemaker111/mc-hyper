// Compile-time shape of the game's class; never packed.
package net.minecraft.util;

public interface RandomSource { int nextInt(int below); default double nextDouble() { return 0; } }
