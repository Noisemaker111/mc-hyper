// Compile-time shape of the game's or Netty's class; never packed.
package io.netty.util.concurrent;

public interface GenericFutureListener<F extends Future<?>> extends java.util.EventListener { void operationComplete(F future) throws Exception; }
