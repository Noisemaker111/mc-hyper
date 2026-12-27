// Compile-time shape of the game's class; never packed.
package net.minecraft.util.profiling;

public interface ProfilerFiller { default void push(String at) { } default void pop() { } }
