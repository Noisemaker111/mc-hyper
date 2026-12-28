// Compile-time shape of the game's class; never packed.
package net.minecraft.core;

/** patch/TagPatch makes the tags visible and adds the mchyper member. */
public interface Holder<T> {
    T value();
    boolean is(net.minecraft.resources.ResourceKey<T> k);
    java.util.Optional<net.minecraft.resources.ResourceKey<T>> unwrapKey();
    abstract class Reference<T> implements Holder<T> {
        public java.util.Set<net.minecraft.tags.TagKey<T>> tags;
        public Object mchyper$known;
    }
}
