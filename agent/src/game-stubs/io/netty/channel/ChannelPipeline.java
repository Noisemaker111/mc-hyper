// Compile-time shape of the game's or Netty's class; never packed.
package io.netty.channel;

public interface ChannelPipeline extends Iterable<java.util.Map.Entry<String, ChannelHandler>> { ChannelHandlerContext context(ChannelHandler h); }
