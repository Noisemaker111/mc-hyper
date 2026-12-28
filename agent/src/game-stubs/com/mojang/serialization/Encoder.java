// Compile-time shape of the game's class; never packed.
package com.mojang.serialization;

public interface Encoder<A> { default <T> DataResult<T> encodeStart(DynamicOps<T> ops, A a) { return null; } }
