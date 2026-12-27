// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.block.state;

/** patch/TickPatch makes both fields visible; the mchyper members are added by patch/MeshPatch. */
public abstract class BlockBehaviour {
    public interface StatePredicate { }
    public static class Properties {
        public StatePredicate isRedstoneConductor;
        public static Properties of() { return null; }
    }
    public abstract static class BlockStateBase {
        public final StatePredicate isRedstoneConductor = null;
        public byte mchyper$full;
        public Object mchyper$sides;
    }
}
