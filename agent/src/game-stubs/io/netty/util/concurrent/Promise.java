// Compile-time shape of the game's or Netty's class; never packed.
package io.netty.util.concurrent;

public interface Promise<V> extends Future<V> { boolean tryFailure(Throwable cause); }
