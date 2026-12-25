// The game's own outgoing handlers, from the bundle unpacker to the length prepender, sending what a player in a crowd is sent each tick.
// The outcome is what a client would decode from the stream, packet by packet, and that every write was told it was done. See "Adding a family" in agent/README.md.
import io.netty.buffer.ByteBuf;
import io.netty.channel.*;
import io.netty.channel.embedded.EmbeddedChannel;
import java.security.*;
import java.util.*;
import java.util.zip.Inflater;
import net.minecraft.SharedConstants;
import net.minecraft.core.RegistryAccess;
import net.minecraft.network.*;
import net.minecraft.network.chat.Component;
import net.minecraft.network.protocol.Packet;
import net.minecraft.network.protocol.game.*;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.phys.Vec3;
import net.neoforged.neoforge.network.filters.GenericPacketSplitter;

public class WireFamily {
  static final int TICKS = 60, PER_TICK = 650;

  public static void main(String[] a) throws Exception {
    java.io.PrintStream out = System.out;
    noMods();
    SharedConstants.tryDetectVersion();
    Bootstrap.bootStrap();
    var info = GameProtocols.CLIENTBOUND_TEMPLATE.bind(RegistryFriendlyByteBuf.decorator(RegistryAccess.fromRegistryOfRegistries(net.minecraft.core.registries.BuiltInRegistries.REGISTRY)));
    Random r = new Random(3);
    List<List<Packet<?>>> ticks = new ArrayList<>();
    for (int t = 0; t < TICKS; t++) {
      List<Packet<?>> l = new ArrayList<>();
      for (int i = 0; i < PER_TICK; i++) {
        int id = r.nextInt(1500);
        short dx = (short) r.nextInt(900), dy = (short) r.nextInt(200), dz = (short) r.nextInt(900);
        l.add(switch (r.nextInt(20)) {
          case 0, 1, 2, 3, 4, 5 -> new ClientboundMoveEntityPacket.Pos(id, dx, dy, dz, true);
          case 6, 7, 8, 9, 10 -> new ClientboundMoveEntityPacket.PosRot(id, dx, dy, dz, (byte) dx, (byte) dz, true);
          case 11, 12, 13, 14, 15 -> new ClientboundSetEntityMotionPacket(id, new Vec3(r.nextDouble() - 0.5, -0.08, r.nextDouble() - 0.5));
          case 16, 17 -> new ClientboundRemoveEntitiesPacket(id, id + 1, id + 2);
          case 18 -> new ClientboundSetTimePacket(t * 1000L + i, i, true);
          default -> i % 7 == 0 ? new ClientboundSystemChatPacket(Component.literal("line " + i + " " + "words and more words ".repeat(r.nextInt(60))), false)
            : new ClientboundBundlePacket(List.of(new ClientboundSetEntityMotionPacket(id, Vec3.ZERO), new ClientboundRemoveEntitiesPacket(id)));
        });
      }
      ticks.add(l);
    }
    EmbeddedChannel c = new EmbeddedChannel();
    c.pipeline().addLast("prepender", new Varint21LengthFieldPrepender()).addLast("compress", new CompressionEncoder(256)).addLast("encoder", new PacketEncoder<>(info))
      .addLast("neoforge:splitter", new GenericPacketSplitter()).addLast("unbundler", new PacketBundleUnpacker(info.bundlerInfo()));
    Meter m = null;
    int[] done = {0};
    Set<String> digests = new HashSet<>();
    for (int lap = 0; lap < 24; lap++) {
      if (lap <= 14) m = new Meter();
      List<ByteBuf> sent = new ArrayList<>();
      done[0] = 0;
      m.start();
      for (List<Packet<?>> l : ticks) {
        for (Packet<?> p : l) c.write(p).addListener(f -> { if (f.isSuccess()) done[0]++; });
        c.flush();
        for (ByteBuf b; (b = c.readOutbound()) != null; ) sent.add(b);
      }
      m.stop();
      if (lap < 2 || lap == 23) digests.add(done[0] + "-" + digest(sent));
      for (ByteBuf b : sent) b.release();
    }
    c.finishAndReleaseAll();
    System.setOut(out);
    m.print("net-protocol.batch", TICKS * PER_TICK, digests.size() == 1 ? digests.iterator().next() : "CHANGED-BETWEEN-LAPS");
  }

  /** NeoForge's build of the game asks its loader for the mods present: none. */
  static void noMods() throws Exception {
    for (var m : net.neoforged.fml.loading.LoadingModList.class.getDeclaredMethods()) if (m.getName().equals("of")) {
      Object[] none = new Object[m.getParameterCount()];
      for (int i = 0; i < none.length; i++) none[i] = m.getParameterTypes()[i] == Map.class ? Map.of() : List.of();
      m.invoke(null, none);
      return;
    }
    throw new AssertionError("no LoadingModList.of");
  }

  static String digest(List<ByteBuf> sent) throws Exception {
    ByteBuf all = io.netty.buffer.Unpooled.buffer();
    for (ByteBuf b : sent) all.writeBytes(b, b.readerIndex(), b.readableBytes());
    MessageDigest d = MessageDigest.getInstance("SHA-256");
    int packets = 0;
    Inflater z = new Inflater();
    while (all.isReadable()) {
      int n = VarInt.read(all), end = all.readerIndex() + n, size = VarInt.read(all);
      byte[] body = new byte[end - all.readerIndex()];
      all.readBytes(body);
      if (size != 0) {
        z.reset();
        z.setInput(body);
        body = new byte[size];
        if (z.inflate(body) != size) throw new AssertionError("short packet");
      }
      d.update(java.nio.ByteBuffer.allocate(8).putInt(size == 0 ? 0 : 1).putInt(body.length).array());
      d.update(body);
      packets++;
    }
    return packets + "-" + HexFormat.of().formatHex(d.digest(), 0, 12);
  }
}
