// Compile-time shape of the game's class; never packed.
package net.minecraft.util.random;

public interface WeightedEntry {
    final class Wrapper<T> { public T data() { return null; } }
    class IntrusiveBase implements WeightedEntry { public Weight getWeight() { return null; } }
}
