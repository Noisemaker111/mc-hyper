// The game's own CompressionEncoder and CompressionDecoder over chunk packets built from a real region's sections, heightmaps and light. See FAMILIES in agent/README.md.
import io.netty.buffer.ByteBuf;
import io.netty.buffer.ByteBufUtil;
import io.netty.buffer.PooledByteBufAllocator;
import io.netty.buffer.Unpooled;
import io.netty.channel.embedded.EmbeddedChannel;
import java.io.DataInputStream;
import java.nio.file.*;
import java.security.*;
import java.util.*;
import java.util.zip.Inflater;
import net.minecraft.nbt.*;
import net.minecraft.network.CompressionDecoder;
import net.minecraft.network.CompressionEncoder;
import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.network.VarInt;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.chunk.storage.*;

public class PacketFamily {
  static final int CHUNKS = 320;

  /** The level chunk with light packet's layout; block and biome ids are numbered in order of first sight instead of by the game's registry. */
  static byte[] packet(CompoundTag chunk, Map<String, Integer> ids) {
    FriendlyByteBuf out = new FriendlyByteBuf(Unpooled.buffer()), sections = new FriendlyByteBuf(Unpooled.buffer());
    out.writeVarInt(0x27);
    out.writeInt(chunk.getInt("xPos"));
    out.writeInt(chunk.getInt("zPos"));
    out.writeNbt(chunk.getCompound("Heightmaps"));
    List<byte[]> sky = new ArrayList<>(), block = new ArrayList<>();
    BitSet skyMask = new BitSet(), blockMask = new BitSet();
    ListTag list = chunk.getList("sections", 10);
    for (int i = 0; i < list.size(); i++) {
      CompoundTag s = list.getCompound(i);
      if (s.contains("block_states")) {
        sections.writeShort(4096);
        container(sections, s.getCompound("block_states"), ids);
        container(sections, s.getCompound("biomes"), ids);
      }
      if (s.contains("SkyLight")) { skyMask.set(i); sky.add(s.getByteArray("SkyLight")); }
      if (s.contains("BlockLight")) { blockMask.set(i); block.add(s.getByteArray("BlockLight")); }
    }
    out.writeVarInt(sections.readableBytes());
    out.writeBytes(sections);
    out.writeVarInt(0);
    for (BitSet m : List.of(skyMask, blockMask, new BitSet(), new BitSet())) out.writeBitSet(m);
    for (List<byte[]> light : List.of(sky, block)) { out.writeVarInt(light.size()); for (byte[] a : light) out.writeByteArray(a); }
    return ByteBufUtil.getBytes(out);
  }

  /** A paletted container as saved carries the same packed longs the wire does. */
  static void container(FriendlyByteBuf out, CompoundTag c, Map<String, Integer> ids) {
    ListTag palette = (ListTag) c.get("palette");
    long[] data = c.getLongArray("data");
    out.writeByte(data.length == 0 ? 0 : Math.max(1, 32 - Integer.numberOfLeadingZeros(palette.size() - 1)));
    if (data.length != 0) out.writeVarInt(palette.size());
    for (Tag t : palette) out.writeVarInt(ids.computeIfAbsent(t.toString(), k -> ids.size()));
    out.writeLongArray(data);
  }

  /** What the frame holds, read with the JDK's own zlib. */
  static byte[] content(byte[] frame) throws Exception {
    ByteBuf b = Unpooled.wrappedBuffer(frame);
    int size = VarInt.read(b);
    byte[] rest = ByteBufUtil.getBytes(b);
    if (size == 0) return rest;
    Inflater f = new Inflater();
    f.setInput(rest);
    byte[] out = new byte[size];
    int n = f.inflate(out);
    if (n != size || !f.finished()) throw new AssertionError("a frame says " + size + " bytes and holds " + n);
    f.end();
    return out;
  }

  public static void main(String[] a) throws Exception {
    Path dir = Files.createTempDirectory("packet-bench"), f = dir.resolve("r.0.0.mca");
    Files.copy(Path.of(a[1]), f);
    List<byte[]> packets = new ArrayList<>();
    Map<String, Integer> ids = new HashMap<>();
    try (RegionFile r = new RegionFile(new RegionStorageInfo("bench", null, "chunk"), f, dir, false)) {
      for (int i = 0; i < CHUNKS; i++) try (DataInputStream in = r.getChunkDataInputStream(new ChunkPos(i & 31, i >> 5))) { if (in != null) packets.add(packet(NbtIo.read(in), ids)); }
    }
    for (Path p : List.of(f, dir)) Files.delete(p);
    EmbeddedChannel encoder = new EmbeddedChannel(new CompressionEncoder(256)), decoder = new EmbeddedChannel(new CompressionDecoder(256, true));
    MessageDigest encoded = MessageDigest.getInstance("SHA-256"), decoded = MessageDigest.getInstance("SHA-256");
    Meter encode = null, decode = null;
    long plain = 0, wire = 0;
    for (int pass = 0; pass < 8; pass++) {
      if (pass <= 4) { encode = new Meter(); decode = new Meter(); }
      List<ByteBuf> in = new ArrayList<>(), frames = new ArrayList<>(), back = new ArrayList<>();
      for (byte[] p : packets) in.add(PooledByteBufAllocator.DEFAULT.directBuffer(p.length).writeBytes(p));
      encode.start();
      for (ByteBuf b : in) { encoder.writeOutbound(b); frames.add(encoder.readOutbound()); }
      encode.stop();
      List<byte[]> held = new ArrayList<>();
      for (ByteBuf b : frames) held.add(ByteBufUtil.getBytes(b));
      decode.start();
      for (ByteBuf b : frames) { decoder.writeInbound(b); back.add(decoder.readInbound()); }
      decode.stop();
      for (int i = 0; i < packets.size(); i++) {
        byte[] c = content(held.get(i)), d = ByteBufUtil.getBytes(back.get(i));
        if (!Arrays.equals(c, packets.get(i)) || !Arrays.equals(d, packets.get(i))) throw new AssertionError("packet " + i + " changed in pass " + pass);
        if (pass == 7) { encoded.update(c); decoded.update(d); plain += c.length; wire += held.get(i).length; }
        back.get(i).release();
      }
    }
    System.err.println("packet bytes " + plain / packets.size() + " average, on the wire " + wire / packets.size());
    System.out.println("WIRE " + wire / packets.size() + " of " + plain / packets.size());
    encode.print("net-protocol.compress", packets.size(), HexFormat.of().formatHex(encoded.digest()));
    decode.print("net-protocol.decompress", packets.size(), HexFormat.of().formatHex(decoded.digest()));
  }
}
