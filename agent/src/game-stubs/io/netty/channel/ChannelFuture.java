// Compile-time shape of the game's or Netty's class; never packed.
package io.netty.channel;

import io.netty.util.concurrent.*;
public interface ChannelFuture extends Future<Void> { ChannelFuture addListener(GenericFutureListener<? extends Future<? super Void>> l); boolean isVoid(); }
