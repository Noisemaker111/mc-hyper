// Test stub with Netty's name so fixtures have the same superclass shape as real decoders; never shipped.
package io.netty.handler.codec;

public abstract class ByteToMessageDecoder {
    protected abstract void decode(io.netty.channel.ChannelHandlerContext ctx, io.netty.buffer.ByteBuf in, java.util.List<Object> out) throws Exception;
}
