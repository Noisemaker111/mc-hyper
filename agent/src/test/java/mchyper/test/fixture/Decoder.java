// Fixture: packet decompression decoder shape (Netty decoder owning an Inflater).
package mchyper.test.fixture;

import io.netty.buffer.ByteBuf;
import io.netty.channel.ChannelHandlerContext;
import io.netty.handler.codec.ByteToMessageDecoder;
import java.util.List;
import java.util.zip.Inflater;

public class Decoder extends ByteToMessageDecoder {
    private final Inflater inflater = new Inflater();

    @Override protected void decode(ChannelHandlerContext ctx, ByteBuf in, List<Object> out) throws Exception {
        inflater.setInput(in.data);
        byte[] b = new byte[1 << 20];
        int n = inflater.inflate(b);
        inflater.reset();
        out.add(java.util.Arrays.copyOf(b, n));
    }
}
