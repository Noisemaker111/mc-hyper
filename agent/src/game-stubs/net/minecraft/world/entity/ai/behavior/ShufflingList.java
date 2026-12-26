// Compile-time shape of the game's class; never packed.
package net.minecraft.world.entity.ai.behavior;

/** patch/MindPatch makes the fields visible and adds the one with a dollar. */
public class ShufflingList<U> {
    public java.util.List<WeightedEntry<U>> entries;
    public static class WeightedEntry<T> {
        public T data;
        public Object mchyper$needs;
    }
}
