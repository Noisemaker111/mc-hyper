import io.netty.buffer.ByteBufUtil;
import io.netty.buffer.Unpooled;
import java.util.*;
import net.minecraft.network.ConnectionProtocol;
import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.resources.ResourceLocation;
import net.neoforged.neoforge.network.payload.*;

/** Exercise actual 21.1.268 payloads, independently of the Rust adapter. */
public class StockChannels {
    static <T> void sample(String name, StreamCodec<FriendlyByteBuf, T> codec, T payload) {
        var buffer = new FriendlyByteBuf(Unpooled.buffer());
        try {
            codec.encode(buffer, payload);
            String bytes = ByteBufUtil.hexDump(buffer);
            T decoded = codec.decode(buffer);
            if (!payload.equals(decoded) || buffer.isReadable()) throw new AssertionError(name);
            System.out.println("VECTOR " + name + " " + bytes);
        } finally {
            buffer.release();
        }
    }

    public static void main(String[] args) {
        for (String raw : List.of("a:one", "one", ":one", "a:one\0a:one\0", "a:one\0\0b:two",
                "a:ONE", "a:b:c", "a/b:c", "a:", "a:one\0BAD\0b:two\0", "a:é", "a:one\0b:two")) {
            var buf = new FriendlyByteBuf(Unpooled.wrappedBuffer(raw.getBytes(java.nio.charset.StandardCharsets.UTF_8)));
            String bytes = ByteBufUtil.hexDump(buf);
            try {
                var ids = MinecraftRegisterPayload.STREAM_CODEC.decode(buf).newChannels();
                String expected = String.join(",", ids.stream().map(Object::toString).sorted().toList());
                System.out.println("VECTOR decode " + bytes + " " + expected);
            } catch (RuntimeException failure) {
                System.out.println("VECTOR decode " + bytes + " ERROR");
            } finally {
                buf.release();
            }
        }
        sample("version", CommonVersionPayload.STREAM_CODEC, new CommonVersionPayload());
        for (int count : new int[]{0, 1, 2, 127, 128}) {
            var channels = new TreeSet<ResourceLocation>(Comparator.comparing(ResourceLocation::toString));
            for (int i = 0; i < count; i++) channels.add(ResourceLocation.parse("probe:path/" + i));
            sample("minecraft-" + count, MinecraftRegisterPayload.STREAM_CODEC, new MinecraftRegisterPayload(channels));
            sample("common-" + count, CommonRegisterPayload.STREAM_CODEC,
                    new CommonRegisterPayload(1, ConnectionProtocol.PLAY, channels));
        }
    }
}
