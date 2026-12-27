// The game's own BiomeManager.getBiome, asked for blocks as making a chunk and ticking one ask: near each other, at every height, on both sides of
// zero. What is compared is where it looks each biome up. See "Adding a family" in agent/README.md.
import java.util.*;
import net.minecraft.core.BlockPos;
import net.minecraft.world.level.biome.BiomeManager;

public class ZoomFamily {
  static final int BLOCKS = 40000, LAPS = 60;
  static long seen;

  public static void main(String[] a) {
    BiomeManager[] worlds = { new BiomeManager((x, y, z) -> { seen = (seen ^ x * 73856093L ^ y * 19349663L ^ z * 83492791L) * 0x100000001b3L; return null; }, BiomeManager.obfuscateSeed(5)),
      new BiomeManager((x, y, z) -> { seen = (seen ^ x * 73856093L ^ y * 19349663L ^ z * 83492791L) * 0x100000001b5L; return null; }, -7046029254386353131L) };
    Random r = new Random(5);
    BlockPos[] at = new BlockPos[BLOCKS];
    for (int i = 0, x = 0, z = 0; i < BLOCKS; i++) {
      if (i % 256 == 0) { x = r.nextInt(60000) - 30000; z = r.nextInt(60000) - 30000; }
      at[i] = new BlockPos(x + r.nextInt(16), r.nextInt(384) - 64, z + r.nextInt(16));
    }
    Meter m = new Meter();
    Set<Long> digests = new HashSet<>();
    for (int lap = 0; lap < LAPS; lap++) {
      if (lap == LAPS / 2) m = new Meter();
      seen = 1;
      m.start();
      for (int i = 0; i < BLOCKS; i++) worlds[i & 1].getBiome(at[i]);
      m.stop();
      digests.add(seen);
    }
    m.print("worldgen-chunks.biome-corner", BLOCKS / 100, digests.size() == 1 ? Long.toHexString(seen) : "unstable");
  }
}
