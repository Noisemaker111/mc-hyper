// The game's own PalettedContainer.write for every section of a saved region, into a buffer over a byte array as a chunk packet does it. See "Adding a family" in agent/README.md.
import io.netty.buffer.Unpooled;
import java.nio.file.Path;
import java.util.*;
import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.world.level.chunk.*;

public class LongsFamily {
  static final int LAPS = 60;

  public static void main(String[] a) throws Throwable {
    MovementFamily.boot();
    LightingFamily.World w = LightingFamily.load(Path.of(a[1]));
    List<PalettedContainer<?>> all = new ArrayList<>();
    for (ChunkAccess c : w.chunks) for (LevelChunkSection s : c.getSections()) if (!s.hasOnlyAir()) all.add(s.getStates());
    int size = 0;
    for (PalettedContainer<?> p : all) size += p.getSerializedSize();
    Set<String> digests = new HashSet<>();
    Meter m = null;
    for (int lap = 0; lap < LAPS; lap++) {
      if (lap == 0 || lap == LAPS / 2) m = new Meter();
      byte[] bytes = new byte[size];
      FriendlyByteBuf to = new FriendlyByteBuf(Unpooled.wrappedBuffer(bytes));
      to.writerIndex(0);
      m.start();
      for (PalettedContainer<?> p : all) p.write(to);
      m.stop();
      long seen = Arrays.hashCode(bytes) * 31L + to.writerIndex();
      digests.add(Long.toHexString(seen));
    }
    m.print("net-protocol.long-arrays", all.size(), digests.size() == 1 ? digests.iterator().next() : "unstable");
  }
}
