// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.levelgen;

/** patch/TickPatch makes the seed visible. */
public class LegacyRandomSource implements net.minecraft.util.RandomSource { public int nextInt(int below) { return 0; } public final java.util.concurrent.atomic.AtomicLong seed = null; }
