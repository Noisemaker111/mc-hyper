// Compile-time shape of the game's or Netty's class; never packed.
package io.netty.util.concurrent;

public interface Future<V> { boolean isSuccess(); Throwable cause(); }
