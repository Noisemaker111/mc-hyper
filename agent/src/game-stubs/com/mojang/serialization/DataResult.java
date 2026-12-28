// Compile-time shape of the game's class; never packed.
package com.mojang.serialization;

public interface DataResult<R> {
    static <R> DataResult<R> success(R r) { return null; }
    java.util.Optional<R> result();
}
