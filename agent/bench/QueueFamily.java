// Scheduled ticks waiting and coming due: the game's own LevelTicks over the chunks of a busy place, with water, leaves, redstone and machines asking again and again, chunks saved, unloaded and
// loaded, an area cleared and one copied, and ticks taken out while a chunk's are walked. See "Adding a family" in agent/README.md.
import java.util.*;
import it.unimi.dsi.fastutil.objects.*;
import net.minecraft.core.*;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.nbt.*;
import net.minecraft.util.profiling.InactiveProfiler;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.levelgen.structure.BoundingBox;
import net.minecraft.world.ticks.*;

public class QueueFamily {
  static final int SIDE = 20, TICKS = 120, LAPS = 16;
  static long seen, order, now;
  static int ran;
  static void saw(long v) { seen = (seen ^ v) * 0x100000001b3L; }

  static LevelTicks<Block> level;
  static Random r;
  static Block[] kinds;

  static void ask(BlockPos p, Block b, int in, TickPriority how) { level.schedule(new ScheduledTick<>(b, p, now + in, how, order++)); }

  static void saw(ListTag t) { saw(t.size()); for (Tag x : t) { CompoundTag c = (CompoundTag) x; saw(c.getString("i").hashCode() * 31L + c.getInt("x") * 7L + c.getInt("y") * 961L + c.getInt("z") * 13L + c.getInt("t") * 3L + c.getInt("p")); } }

  static ListTag save(LevelChunkTicks<Block> c) { return c.save(now, b -> BuiltInRegistries.BLOCK.getKey(b).toString()); }

  /** Has the drop-in, when it is there, find its queues wrong: the game's own take over with what waits in them. */
  static void off() throws Exception {
    Class<?> s;
    try { s = Class.forName("mchyper.bridge.Shadow", true, null); } catch (ClassNotFoundException plain) { return; }
    java.lang.reflect.Method m = s.getDeclaredMethod("unsupported", String.class);
    m.setAccessible(true);
    Object family = s.getMethod("get", String.class).invoke(null, "block-tick.scheduled-queue");
    if (family != null) m.invoke(family, "the bench's last lap");
  }

  public static void main(String[] a) throws Throwable {
    MovementFamily.boot();
    kinds = new Block[] { Blocks.OAK_LEAVES, Blocks.REPEATER, Blocks.OBSERVER, Blocks.WATER, Blocks.HOPPER, Blocks.SAND, Blocks.COMPARATOR };
    Meter m = null;
    Set<String> digests = new HashSet<>();
    for (int lap = 0; lap < LAPS; lap++) {
      if (lap <= LAPS / 2) m = new Meter();
      seen = 1;
      order = 0;
      now = 1000;
      ran = 0;
      r = new Random(4);
      List<LevelChunkTicks<Block>> chunks = new ArrayList<>();
      level = new LevelTicks<>(at -> (at & 31) != 7 || (now & 3) == 0, () -> InactiveProfiler.INSTANCE);
      for (int i = 0; i < SIDE * SIDE; i++) { LevelChunkTicks<Block> c = new LevelChunkTicks<>(); chunks.add(c); level.addContainer(new ChunkPos(i % SIDE, i / SIDE), c); }
      for (int t = 0; t < TICKS; t++) {
        now++;
        if (lap == LAPS - 1 && t == 60) off(); // with ticks waiting everywhere
        m.start0(t == 0);
        for (int i = 0; i < 60; i++) { // a change beside a block, which tells its neighbours, and they theirs
          int spot = r.nextInt(12), x = 8 + spot % 4 * 70 + r.nextInt(20), y = 60 + r.nextInt(8), z = 8 + spot / 4 * 70 + r.nextInt(20);
          Block b = kinds[r.nextInt(kinds.length)];
          for (Direction d : Direction.values()) ask(new BlockPos(x, y, z).relative(d), b, 1 + r.nextInt(5), b == Blocks.REPEATER ? TickPriority.VERY_HIGH : b == Blocks.COMPARATOR ? TickPriority.HIGH : TickPriority.NORMAL);
          if (level.hasScheduledTick(new BlockPos(x, y, z), b)) saw(3);
        }
        level.tick(now, t % 10 == 9 ? 40 : 65536, (p, b) -> {
          ran++;
          saw(p.asLong() * 31 + BuiltInRegistries.BLOCK.getId(b));
          if (b == Blocks.REPEATER && level.willTickThisTick(p.above(), b)) saw(5);
          if ((ran & 7) < 3 && p.getY() > 50) ask(p.relative(Direction.values()[ran % 6]), b, 1 + (ran & 3), TickPriority.NORMAL);
          if ((ran & 63) == 0) ask(p, b, 400, TickPriority.LOW); // one that waits long
        });
        m.pause();
        if (t % 20 == 13) { // what the game does now and then, not timed
          for (int k = 0; k < 12; k++) {
            int i = r.nextInt(chunks.size());
            ChunkPos at = new ChunkPos(i % SIDE, i / SIDE);
            ListTag saved = save(chunks.get(i));
            saw(saved);
            level.removeContainer(at);
            LevelChunkTicks<Block> c = LevelChunkTicks.load(saved, s -> BuiltInRegistries.BLOCK.getOptional(net.minecraft.resources.ResourceLocation.parse(s)), at);
            c.unpack(now);
            chunks.set(i, c);
            level.addContainer(at, c);
          }
          level.clearArea(new BoundingBox(70, 62, 8, 90, 64, 40));
          level.copyArea(new BoundingBox(140, 60, 8, 160, 63, 30), new Vec3i(0, 5, 3));
          order += 100000;
          for (LevelChunkTicks<Block> c : chunks) if (c.count() > 3) { c.removeIf(q -> (q.pos().getX() + q.pos().getZ()) % 5 == 0); saw(save(c)); }
          level.schedule(new ScheduledTick<>(Blocks.SAND, new BlockPos(9, 9000, 9), now + 2, order++)); // outside any world
          saw(level.hasScheduledTick(new BlockPos(9, 9000, 9), Blocks.SAND) ? 1 : 2);
          saw(level.hasScheduledTick(new BlockPos(9, 9000 - 4096 * 2, 9), Blocks.SAND) ? 1 : 2);
        }
        saw(level.count());
      }
      m.stop0();
      for (LevelChunkTicks<Block> c : chunks) saw(save(c));
      digests.add(Long.toHexString(seen));
    }
    System.err.println(ran + " ticks ran");
    m.print("block-tick.scheduled-queue", ran, digests.size() == 1 ? digests.iterator().next() : "CHANGED-BETWEEN-LAPS");
    System.exit(0);
  }
}
