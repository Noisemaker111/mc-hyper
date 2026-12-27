// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.redstone;

/** patch/LeafPatch makes its members visible. */
public class CollectingNeighborUpdater implements NeighborUpdater {
    public final net.minecraft.world.level.Level level = null;
    public final int maxChainedNeighborUpdates = hashCode();
    public final java.util.ArrayDeque<NeighborUpdates> stack = null;
    public final java.util.List<NeighborUpdates> addedThisLayer = null;
    public int count;
    public void mchyper$open$runUpdates() { }
    interface NeighborUpdates { boolean runNext(net.minecraft.world.level.Level l); }
}
