// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.block.state;

/** patch/TickPatch makes both fields visible; the mchyper members are added by patch/MeshPatch and patch/LeafPatch. */
public abstract class BlockBehaviour {
    public interface StatePredicate { }
    public static class Properties {
        public StatePredicate isRedstoneConductor;
        public static Properties of() { return null; }
    }
    public abstract static class BlockStateBase extends StateHolder<net.minecraft.world.level.block.Block, BlockState> {
        public byte mchyper$leaf;
        public final StatePredicate isRedstoneConductor = null;
        public byte mchyper$full;
        public Object mchyper$sides;
    }
}
