// Test stub with Netty's name so fixtures have the same superclass shape as real encoders; never shipped.
package io.netty.handler.codec;

public abstract class MessageToByteEncoder<I> {
    protected abstract void encode(io.netty.channel.ChannelHandlerContext ctx, I msg, io.netty.buffer.ByteBuf out) throws Exception;
}
