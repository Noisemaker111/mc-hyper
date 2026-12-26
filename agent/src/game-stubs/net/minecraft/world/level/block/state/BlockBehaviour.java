// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.block.state;

/** patch/TickPatch makes both fields visible. */
public abstract class BlockBehaviour {
    public interface StatePredicate { }
    public static class Properties {
        public StatePredicate isRedstoneConductor;
        public static Properties of() { return null; }
    }
    public abstract static class BlockStateBase { public final StatePredicate isRedstoneConductor = null; }
}
