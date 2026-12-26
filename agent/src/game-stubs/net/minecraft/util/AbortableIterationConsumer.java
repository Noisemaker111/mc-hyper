// Compile-time shape of the game's class; never packed.
package net.minecraft.util;

public interface AbortableIterationConsumer<T> {
    enum Continuation { CONTINUE; public boolean shouldAbort() { return false; } }
    Continuation accept(T t);
}
