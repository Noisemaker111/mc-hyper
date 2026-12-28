// The game's own FlowingFluid.getSpread over real chunks of a saved region: water already there that borders something it could flow into, and water on
// open ground, where the search for a way down is longest. Then whole ticks of water as a new chunk has them, in sections nothing has looked at before:
// 99 in 100 lie still between water and stone (418,561 of 421,493 in the recorded "crowd" session). What the ticks would change is noted, not done. See "Adding a family" in agent/README.md.
import java.lang.invoke.*;
import java.nio.file.Path;
import java.util.*;
import net.minecraft.core.*;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.level.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.level.material.*;
import net.minecraft.world.phys.Vec3;

public class SpreadFamily {
  static final int EACH = 3000, LAPS = 40;

  static class Shore extends MovementFamily.Land {
    GameRules rules;
    long told;
    void tell(Object what, BlockPos p) { told = (told ^ what.hashCode()) * 0x100000001b3L ^ p.asLong(); }
    @Override public boolean setBlock(BlockPos p, BlockState s, int how) { tell(Block.getId(s) * 64 + how, p); return true; }
    @Override public void scheduleTick(BlockPos p, Fluid f, int in) { tell(in, p); }
    @Override public void updateNeighborsAt(BlockPos p, Block b) { tell(7, p); }
    @Override public GameRules getGameRules() { return rules; }
    @Override public LevelChunk getChunk(int x, int z) { return (LevelChunk) getChunkForCollisions(x, z); }
  }

  public static void main(String[] a) throws Throwable {
    Shore l = MovementFamily.land(Shore.class, Path.of(a[1]));
    l.rules = new GameRules();
    TagFamily.tags(); // water falls into water unless a tag says that it is water
    MethodHandle spread = MethodHandles.privateLookupIn(FlowingFluid.class, MethodHandles.lookup()).unreflect(MovementFamily.open(FlowingFluid.class.getDeclaredMethod("getSpread", Level.class, BlockPos.class, BlockState.class)));
    // NeoForge's own mod registers the kinds of fluid; no mod runs here
    SurroundingsFamily.kind(net.neoforged.neoforge.common.NeoForgeMod.EMPTY_TYPE, net.neoforged.neoforge.fluids.FluidType.Properties.create().motionScale(1).canPushEntity(false).pathType(null).adjacentPathType(null));
    SurroundingsFamily.kind(net.neoforged.neoforge.common.NeoForgeMod.WATER_TYPE, net.neoforged.neoforge.fluids.FluidType.Properties.create());
    SurroundingsFamily.kind(net.neoforged.neoforge.common.NeoForgeMod.LAVA_TYPE, net.neoforged.neoforge.fluids.FluidType.Properties.create().motionScale(0.0023333333333333335).pathType(net.minecraft.world.level.pathfinder.PathType.LAVA).adjacentPathType(null));
    MovementFamily.Mob walker = MovementFamily.mob(MovementFamily.Mob.class, l, 1);
    MovementFamily.put(walker, new double[] { 0.6, 1.95 }, 40, 80, 40);
    MovementFamily.open(Entity.class.getDeclaredMethod("collide", Vec3.class)).invoke(walker, new Vec3(0.1, -0.1, 0.1)); // creatures walk before water flows: this loads all the movement code
    List<BlockPos> at = new ArrayList<>(), shore = new ArrayList<>(), still = new ArrayList<>();
    int side = LightingFamily.SIDE * 16;
    for (int y = -50; y < 200; y++) for (int z = 8; z < side - 8; z++) for (int x = 8; x < side - 8; x++) {
      BlockPos p = new BlockPos(x, y, z);
      if (!l.getFluidState(p).getType().isSame(Fluids.WATER)) continue;
      for (Direction d : Direction.Plane.HORIZONTAL) if (!l.getFluidState(p.relative(d)).isSource() && !l.getBlockState(p.relative(d)).isCollisionShapeFullBlock(l, p.relative(d))) { shore.add(p); break; }
    }
    for (int y = -50; y < 200; y++) for (int z = 8; z < side - 8; z++) for (int x = 8; x < side - 8; x++) {
      BlockPos p = new BlockPos(x, y, z);
      if (!l.getBlockState(p).is(Blocks.WATER) || !l.getFluidState(p).isSource()) continue;
      int water = 0, stone = 0;
      for (Direction d : Direction.values()) if (d != Direction.UP) { BlockPos q = p.relative(d); if (l.getFluidState(q).isSource()) water++; else if (l.getBlockState(q).isCollisionShapeFullBlock(l, q)) stone++; }
      if (water + stone == 5 && stone > 0) still.add(p);
    }
    Collections.shuffle(shore, new Random(5));
    Collections.shuffle(still, new Random(5));
    at.addAll(shore.subList(0, Math.min(EACH, shore.size())));
    Random r = new Random(5);
    for (int tries = 0; at.size() < EACH * 2 && tries < EACH * 20; tries++) {
      BlockPos.MutableBlockPos p = new BlockPos.MutableBlockPos(8 + r.nextInt(side - 16), 319, 8 + r.nextInt(side - 16));
      while (p.getY() > -60 && l.getBlockState(p).isAir()) p.move(0, -1, 0);
      if (p.getY() > -60) at.add(p.move(0, 1, 0).immutable()); // else no chunk was saved there
    }
    BlockState thin = Fluids.FLOWING_WATER.getFlowing(7, false).createLegacyBlock();
    BlockState[] from = new BlockState[at.size()];
    for (int i = 0; i < from.length; i++) from[i] = l.getFluidState(at.get(i)).isEmpty() ? thin : l.getBlockState(at.get(i));
    Set<String> digests = new HashSet<>();
    Meter m = new Meter();
    for (int lap = 0; lap < LAPS; lap++) {
      if (lap == LAPS / 2) m = new Meter();
      long seen = 1;
      m.start();
      for (int i = 0; i < from.length; i++) {
        Map<Direction, FluidState> got = (Map<Direction, FluidState>) spread.invokeExact((FlowingFluid) Fluids.FLOWING_WATER, (Level) l, at.get(i), from[i]);
        for (Map.Entry<Direction, FluidState> e : got.entrySet()) seen = (seen ^ e.getKey().ordinal() * 31 + e.getValue().getAmount() * 7 + (e.getValue().isSource() ? 1 : 0)) * 0x100000001b3L;
        seen = seen * 31 + got.size();
      }
      m.stop();
      digests.add(Long.toHexString(seen));
    }
    m.print("fluid-random-tick.water-spread", from.length, digests.size() == 1 ? digests.iterator().next() : "unstable:" + digests);
    settle(l, shore, still);
  }

  static void settle(Shore l, List<BlockPos> shore, List<BlockPos> still) throws Throwable {
    Map<Long, List<BlockPos>> chunks = new TreeMap<>();
    for (BlockPos p : shore) { // a block with something in it drops that, which takes a server
      boolean clear = true;
      for (Direction d : Direction.values()) { BlockState s = l.getBlockState(p.relative(d)); clear &= s.isAir() || s.is(Blocks.WATER) && s.getFluidState().isSource() || s.isCollisionShapeFullBlock(l, p); }
      List<BlockPos> of = chunks.computeIfAbsent(ChunkPos.asLong(p.getX() >> 4, p.getZ() >> 4), k -> new ArrayList<>());
      if (clear && of.size() < 4) of.add(p);
    }
    for (BlockPos p : still) {
      List<BlockPos> of = chunks.computeIfAbsent(ChunkPos.asLong(p.getX() >> 4, p.getZ() >> 4), k -> new ArrayList<>());
      if (of.size() < 400) of.add(p);
    }
    int units = 0;
    for (List<BlockPos> of : chunks.values()) units += of.size();
    Set<String> digests = new HashSet<>();
    Meter m = new Meter();
    for (int lap = 0; lap < LAPS; lap++) {
      if (lap == LAPS / 2) m = new Meter();
      for (LevelChunk c : l.chunks) for (int i = 0; i < c.getSections().length; i++) {
        LevelChunkSection was = c.getSections()[i];
        if (!was.hasOnlyAir()) c.getSections()[i] = new LevelChunkSection(was.getStates().copy(), was.getBiomes());
      }
      System.gc(); // so that the maps of the sections before are free again
      l.told = 1;
      m.start();
      for (List<BlockPos> of : chunks.values()) for (BlockPos p : of) l.getFluidState(p).tick(l, p);
      m.stop();
      digests.add(Long.toHexString(l.told));
    }
    m.print("worldgen-chunks.settle", units, digests.size() == 1 ? digests.iterator().next() : "unstable:" + digests);
  }
}
