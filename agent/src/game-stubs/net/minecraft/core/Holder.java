// Compile-time shape of the game's class; never packed.
package net.minecraft.core;

/** patch/TagPatch makes the tags visible and adds the mchyper member. */
public interface Holder<T> {
    default T value() { return null; }
    class Reference<T> implements Holder<T> {
        public java.util.Set<net.minecraft.tags.TagKey<T>> tags;
        public Object mchyper$known;
    }
}
