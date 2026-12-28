// The game's own grass deciding whether it is light enough to spread (SpreadingSnowyDirtBlock.randomTick), and a mod's block that compares light in every way code can, all over a saved
// region lit by the game's own light engine, with lamps on the ground and in the rock: by night, and by day and dusk.
import java.nio.file.Path;
import java.util.*;
import net.minecraft.core.*;
import net.minecraft.server.level.*;
import net.minecraft.util.RandomSource;
import net.minecraft.world.level.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.level.lighting.LevelLightEngine;

public class BrightFamily {
  static final int LAPS = 60, W = LightingFamily.SIDE * 16;
  static long seen;
  static long set;
  static void saw(long v) { seen = seen * 0x100000001b3L ^ v; }

  static class Land extends MovementFamily.Land {
    LevelLightEngine light;
    int dark;
    @Override public LevelLightEngine getLightEngine() { return light; }
    @Override public int getSkyDarken() { return dark; }
    public boolean isAreaLoaded(BlockPos p, int by) { return true; } // NeoForge's
    @Override public boolean setBlock(BlockPos p, BlockState s, int flags, int deep) { set++; saw(p.asLong() * 31 + Block.getId(s)); return true; }
  }

  /** A block of a mod: the number of ways it finds its place light enough. */
  static int mod(LevelReader any, ServerLevel l, BlockPos p) {
    int n = 0;
    if (l.getMaxLocalRawBrightness(p) >= 9) n |= 1;
    if (any.getMaxLocalRawBrightness(p) < 5) n |= 2;
    if (any.getMaxLocalRawBrightness(p) > 7) n |= 4;
    if (l.getMaxLocalRawBrightness(p, 3) <= 11) n |= 8;
    if (any.getRawBrightness(p, 0) >= 15) n |= 16;
    if (l.getRawBrightness(p, -2) > 14) n |= 32; // brighter than any lamp: a number the game must judge
    if (l.getRawBrightness(p, 20) < 1) n |= 64;
    if (l.getMaxLocalRawBrightness(p) > 0) n |= 128;
    return n;
  }

  public static void main(String[] a) throws Throwable {
    java.io.PrintStream out = System.out;
    Land l = MovementFamily.land(Land.class, Path.of(a[1]));
    TrackingFamily.set(l, Level.class, "random", RandomSource.create(1));
    Random r = new Random(5);
    int[] top = new int[W * W];
    for (int z = 0; z < W; z++) for (int x = 0; x < W; x++) { int y = 250; while (y > -60 && l.world.getBlockState(new BlockPos(x, y, z)).isAir()) y--; top[z * W + x] = y + 1; }
    for (int i = 0; i < 500; i++) {
      int x = r.nextInt(W), z = r.nextInt(W), y = i % 3 == 0 ? r.nextInt(100) - 50 : top[z * W + x];
      ChunkAccess c = l.world.at(x >> 4, z >> 4);
      c.getSection(c.getSectionIndex(y)).setBlockState(x & 15, y & 15, z & 15, i % 2 == 0 ? Blocks.TORCH.defaultBlockState() : Blocks.GLOWSTONE.defaultBlockState());
    }
    for (ChunkAccess c : l.world.chunks) c.initializeLightSources();
    l.light = LightingFamily.light(l.world, new Meter());
    BlockPos[] at = new BlockPos[W * W];
    for (int i = 0; i < at.length; i++) at[i] = new BlockPos(i % W, i % 7 == 0 ? r.nextInt(120) - 60 : top[i] - 1, i / W);
    Collections.shuffle(Arrays.asList(at), r);
    BlockState grass = Blocks.GRASS_BLOCK.defaultBlockState();
    for (int day = 0; day < 2; day++) {
      Meter m = null;
      Set<String> digests = new HashSet<>();
      long[] ways = new long[8];
      for (int lap = 0; lap < LAPS; lap++) {
        if (lap <= LAPS / 2) m = new Meter();
        seen = 1;
        set = 0;
        l.random.setSeed(77);
        m.start();
        for (int i = 0; i < at.length; i++) {
          l.dark = day == 0 ? 11 : i % 4 == 0 ? 6 : 0;
          grass.randomTick(l, at[i], l.random);
        }
        m.stop();
        for (int i = 0; i < at.length; i += 3) for (int k = 0; k < 12; k += 5) {
          l.dark = k;
          int n = mod(l, l, at[i].above());
          saw(n);
          for (int b = 0; b < 8; b++) if ((n >> b & 1) != 0) ways[b]++;
        }
        saw(l.random.nextLong());
        digests.add(Long.toHexString(seen));
      }
      System.err.println("found: blocks set " + set + ", light enough by each comparison " + Arrays.toString(ways));
      for (long w : ways) if (w == 0 || set == 0) throw new Error("something never happened");
      System.setOut(out);
      m.print(day == 0 ? "block-tick.light-compare-night" : "block-tick.light-compare-day", at.length, digests.size() == 1 ? digests.iterator().next() : "CHANGED-BETWEEN-LAPS");
    }
    System.exit(0);
  }
}
