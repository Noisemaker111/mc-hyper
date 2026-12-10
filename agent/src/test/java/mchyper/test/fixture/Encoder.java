// Fixture: packet compression encoder shape (Netty encoder owning a Deflater), with no Minecraft names.
package mchyper.test.fixture;

import io.netty.buffer.ByteBuf;
import io.netty.channel.ChannelHandlerContext;
import io.netty.handler.codec.MessageToByteEncoder;
import java.util.zip.Deflater;

public class Encoder extends MessageToByteEncoder<ByteBuf> {
    private final byte[] buf = new byte[8192];
    private final Deflater deflater = new Deflater();

    @Override protected void encode(ChannelHandlerContext ctx, ByteBuf msg, ByteBuf out) {
        deflater.setInput(msg.data, 0, msg.data.length);
        deflater.finish();
        java.io.ByteArrayOutputStream o = new java.io.ByteArrayOutputStream();
        while (!deflater.finished()) o.write(buf, 0, deflater.deflate(buf));
        deflater.reset();
        out.data = o.toByteArray();
    }
}
