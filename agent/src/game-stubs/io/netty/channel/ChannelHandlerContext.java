// Compile-time shape of the game's or Netty's class; never packed.
package io.netty.channel;

public interface ChannelHandlerContext { ChannelPipeline pipeline(); ChannelFuture write(Object msg, ChannelPromise p); ChannelPromise newPromise(); io.netty.buffer.ByteBufAllocator alloc(); }
