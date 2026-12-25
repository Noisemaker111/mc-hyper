// Compile-time shape of the game's or Netty's class; never packed.
package net.minecraft.network;

public class PacketEncoder implements io.netty.channel.ChannelOutboundHandler {
    protected void encode(io.netty.channel.ChannelHandlerContext c, net.minecraft.network.protocol.Packet p, io.netty.buffer.ByteBuf out) throws Exception { }
    public ProtocolInfo getProtocolInfo() { return null; }
}
