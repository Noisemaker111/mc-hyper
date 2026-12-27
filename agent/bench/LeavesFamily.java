// Decaying leaves through the game's own scheduled ticks: woods stand on a saved region's land, their trunks are cut, and every leaf works out how far the next log is, tells its
// neighbours, and falls. The game's own LevelTicks, LeavesBlock, neighbour updates and NeoForge's event run. See "Adding a family" in agent/README.md.
import java.util.*;
import java.lang.reflect.*;
import net.minecraft.core.*;
import net.minecraft.server.level.*;
import net.minecraft.util.RandomSource;
import net.minecraft.util.profiling.InactiveProfiler;
import net.minecraft.world.level.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.level.material.Fluid;
import net.minecraft.world.level.redstone.CollectingNeighborUpdater;
import net.minecraft.world.level.storage.*;
import net.minecraft.world.ticks.*;

public class LeavesFamily {
  static final int WOODS = 10, TREES = 9, TICKS = 40, LAPS = 16;
  /** NeoForge's Level.markAndNotifyBlock, which the benches are not compiled against. */
  static final java.lang.invoke.MethodHandle TELL;
  static {
    try { TELL = java.lang.invoke.MethodHandles.lookup().findVirtual(Level.class, "markAndNotifyBlock", java.lang.invoke.MethodType.methodType(void.class, BlockPos.class, LevelChunk.class, BlockState.class, BlockState.class, int.class, int.class)); }
    catch (ReflectiveOperationException e) { throw new Error(e); }
  }
  static long seen;
  static int ran, set;
  static void saw(long v) { seen = (seen ^ v) * 0x100000001b3L; }

  /** Looks a block up as the game's own level does: through its chunk. */
  static class Land extends ServerLevel {
    LevelChunk[] chunks;
    Land() { super(null, null, null, null, null, null, null, false, 0, null, false, null); } // never run: allocated without it
    @Override public int getHeight() { return LightingFamily.HEIGHT; }
    @Override public int getMinBuildHeight() { return LightingFamily.MIN_Y; }
    WritableLevelData data;
    long time;
    LevelTicks<Block> blocks;
    LevelTicks<Fluid> fluids;
    List<Object[]> undo;
    @Override public LevelChunk getChunk(int x, int z) { return chunks[z * LightingFamily.SIDE + x]; }
    @Override public boolean hasChunk(int x, int z) { return x >= 0 && z >= 0 && x < LightingFamily.SIDE && z < LightingFamily.SIDE; }
    @Override public LevelData getLevelData() { return data; }
    @Override public long getGameTime() { return time; }
    @Override public LevelTicks<Block> getBlockTicks() { return blocks; }
    @Override public LevelTicks<Fluid> getFluidTicks() { return fluids; }
    @Override public BlockEntity getBlockEntity(BlockPos p) { return null; }
    @Override public void sendBlockUpdated(BlockPos p, BlockState a, BlockState b, int flags) { saw(p.asLong() * 31 + Block.getId(a) * 7L + Block.getId(b) + flags); }
    @Override public void onBlockStateChange(BlockPos p, BlockState a, BlockState b) { saw(p.asLong() + 5); }
    @Override public void updateNeighbourForOutputSignal(BlockPos p, Block b) { }
    @Override public boolean removeBlock(BlockPos p, boolean moving) { return setBlock(p, getFluidState(p).createLegacyBlock(), 3, 512); }
    @Override public boolean setBlock(BlockPos p, BlockState s, int flags, int deep) { // the chunk's own bookkeeping (heights, light) left out: nothing here changes it
      LevelChunk c = getChunk(p.getX() >> 4, p.getZ() >> 4);
      if (c == null) return false;
      p = p.immutable();
      BlockState was = c.getSection(c.getSectionIndex(p.getY())).setBlockState(p.getX() & 15, p.getY() & 15, p.getZ() & 15, s);
      if (was == s) return false;
      set++;
      undo.add(new Object[] { p, was });
      try { TELL.invokeExact((Level) this, p, c, was, s, flags, deep); } catch (Throwable t) { throw new Error(t); }
      return true;
    }
    void put(BlockPos p, BlockState s) {
      LevelChunk c = getChunk(p.getX() >> 4, p.getZ() >> 4);
      undo.add(new Object[] { p, c.getSection(c.getSectionIndex(p.getY())).setBlockState(p.getX() & 15, p.getY() & 15, p.getZ() & 15, s) });
    }
  }

  static <T extends Land> T land(Class<T> kind, java.nio.file.Path region) throws Exception {
    MovementFamily.Land from = MovementFamily.land(MovementFamily.Land.class, region);
    T l = TrackingFamily.blank(kind);
    for (Class<?> c : new Class<?>[] { ServerLevel.class, Level.class }) for (Field f : c.getDeclaredFields())
      if (!Modifier.isStatic(f.getModifiers()) && !f.getType().isPrimitive()) TrackingFamily.set(l, c, f.getName(), TrackingFamily.U.getObject(from, TrackingFamily.U.objectFieldOffset(f)));
    l.chunks = from.chunks;
    for (LevelChunk c : l.chunks) TrackingFamily.set(c, LevelChunk.class, "level", l);
    level(l);
    return l;
  }

  static void level(Land l) throws Exception {
    l.undo = new ArrayList<>();
    l.data = (WritableLevelData) Proxy.newProxyInstance(LeavesFamily.class.getClassLoader(), new Class<?>[] { WritableLevelData.class }, (p, m, x) -> m.getName().equals("getGameTime") ? (Object) l.time : null);
    TrackingFamily.set(l, Level.class, "random", RandomSource.create(1));
    TrackingFamily.set(l, Level.class, "neighborUpdater", new CollectingNeighborUpdater(l, 1000000));
    SurroundingsFamily.kind(net.neoforged.neoforge.common.NeoForgeMod.EMPTY_TYPE, net.neoforged.neoforge.fluids.FluidType.Properties.create());
    SurroundingsFamily.kind(net.neoforged.neoforge.common.NeoForgeMod.WATER_TYPE, net.neoforged.neoforge.fluids.FluidType.Properties.create());
    SurroundingsFamily.kind(net.neoforged.neoforge.common.NeoForgeMod.LAVA_TYPE, net.neoforged.neoforge.fluids.FluidType.Properties.create());
    TagFamily.tags();
  }

  static void queues(Land l) {
    l.blocks = new LevelTicks<>(at -> true, () -> InactiveProfiler.INSTANCE);
    l.fluids = new LevelTicks<>(at -> true, () -> InactiveProfiler.INSTANCE);
    for (int z = 0; z < LightingFamily.SIDE; z++) for (int x = 0; x < LightingFamily.SIDE; x++) {
      l.blocks.addContainer(new ChunkPos(x, z), new LevelChunkTicks<>());
      l.fluids.addContainer(new ChunkPos(x, z), new LevelChunkTicks<>());
    }
  }

  static int top(Land l, int x, int z) {
    BlockPos.MutableBlockPos p = new BlockPos.MutableBlockPos();
    int y = 250;
    while (y > -60 && l.getBlockState(p.set(x, y, z)).isAir()) y--;
    return y;
  }

  public static void main(String[] a) throws Throwable {
    Land l = land(Land.class, java.nio.file.Path.of(a[1]));
    Field order = MovementFamily.open(Level.class.getDeclaredField("subTickCount"));
    BlockState[] leaf = { Blocks.OAK_LEAVES.defaultBlockState(), Blocks.BIRCH_LEAVES.defaultBlockState(), Blocks.MANGROVE_LEAVES.defaultBlockState() }, log = { Blocks.OAK_LOG.defaultBlockState(), Blocks.BIRCH_LOG.defaultBlockState(), Blocks.MANGROVE_LOG.defaultBlockState() };
    Meter m = null;
    Set<String> digests = new HashSet<>();
    for (int lap = 0; lap < LAPS; lap++) {
      if (lap <= LAPS / 2) m = new Meter();
      seen = 1;
      ran = set = 0;
      l.time = 1000;
      l.random.setSeed(9);
      order.setLong(l, 0);
      l.undo.clear();
      queues(l);
      Random r = new Random(3);
      List<List<BlockPos>> trunks = new ArrayList<>();
      List<BlockPos> leaves = new ArrayList<>();
      for (int w = 0; w < WOODS; w++) { // a wood: trees four apart, so their leaves touch
        int wx = 16 + r.nextInt(LightingFamily.SIDE * 16 - 48), wz = 16 + r.nextInt(LightingFamily.SIDE * 16 - 48), kind = w % 3;
        List<BlockPos> cut = new ArrayList<>();
        for (int t = 0; t < TREES; t++) {
          int x = wx + t % 3 * 4, z = wz + t / 3 * 4, y = top(l, x, z) + 1;
          for (int dy = 3; dy < 7; dy++) for (int dz = -2; dz <= 2; dz++) for (int dx = -2; dx <= 2; dx++) {
            BlockPos p = new BlockPos(x + dx, y + dy, z + dz);
            if (!l.getBlockState(p).isAir() || dy > 4 && Math.abs(dx) + Math.abs(dz) > 2) continue;
            l.put(p, leaf[kind].setValue(LeavesBlock.DISTANCE, Math.min(7, Math.max(1, Math.abs(dx) + Math.abs(dz)))).setValue(LeavesBlock.PERSISTENT, r.nextInt(40) == 0).setValue(LeavesBlock.WATERLOGGED, r.nextInt(50) == 0));
            leaves.add(p);
          }
          for (int dy = 0; dy < 6; dy++) { BlockPos p = new BlockPos(x, y + dy, z); l.put(p, log[kind]); cut.add(p); }
        }
        trunks.add(cut);
      }
      for (int t = 0; t < TICKS; t++) {
        l.time++;
        m.start0(t == 0);
        if (t < WOODS * 2 && t % 2 == 0) for (BlockPos p : trunks.get(t / 2)) l.setBlock(p, Blocks.AIR.defaultBlockState(), 3, 512);
        l.blocks.tick(l.time, 65536, (p, b) -> { ran++; saw(p.asLong() * 3); BlockState s = l.getBlockState(p); if (s.is(b)) s.tick(l, p, l.random); });
        l.fluids.tick(l.time, 65536, (p, f) -> saw(p.asLong() * 11)); // where the water would go is another family's
        for (int i = 0; i < 60; i++) { // the leaves the random ticks of this tick find; what they drop is left out
          BlockPos p = leaves.get(r.nextInt(leaves.size()));
          BlockState s = l.getBlockState(p);
          if (s.isRandomlyTicking()) l.removeBlock(p, false);
        }
        m.pause();
        saw(l.blocks.count() * 31L + l.fluids.count());
      }
      m.stop0();
      saw(order.getLong(l));
      ArrayList<Object[]> back = new ArrayList<>(l.undo);
      Collections.reverse(back);
      for (Object[] u : back) l.put((BlockPos) u[0], (BlockState) u[1]);
      digests.add(Long.toHexString(seen));
    }
    System.err.println(ran + " leaf ticks, " + set + " blocks set");
    if (ran < 5000 || set < 3000) throw new Error("too little happened: " + ran + " ticks, " + set + " sets");
    m.print("block-tick.leaves", ran, digests.size() == 1 ? digests.iterator().next() : "CHANGED-BETWEEN-LAPS");
    System.exit(0);
  }
}
