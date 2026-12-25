// Compile-time shape of the game's or Netty's class; never packed.
package net.minecraft.network;

/** The two mchyper members are added by patch/WirePatch. */
public class PacketBundleUnpacker implements io.netty.channel.ChannelOutboundHandler {
    public Object mchyper$wire;
    protected void encode(io.netty.channel.ChannelHandlerContext c, net.minecraft.network.protocol.Packet p, java.util.List out) throws Exception { }
}
