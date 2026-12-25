// Compile-time shape of the game's or Netty's class; never packed.
package io.netty.channel;

public interface ChannelPromise extends ChannelFuture, io.netty.util.concurrent.Promise<Void> { boolean trySuccess(); }
