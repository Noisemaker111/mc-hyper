// What a walking creature asks of the game about the blocks around it, over real chunks of a saved region: is it in a fluid, in fire, in a wall, in a block that does something to it, do the blocks
// beside a path's steps worry it, does its box overlap a block's shape, and which beds and jobs are in reach. See "Adding a family" in agent/README.md.
import java.lang.invoke.*;
import java.lang.reflect.*;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.*;
import java.util.function.Predicate;
import java.util.stream.Stream;
import net.minecraft.core.*;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.world.entity.*;
import net.minecraft.world.entity.ai.village.poi.*;
import net.minecraft.world.level.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.level.chunk.storage.*;
import net.minecraft.world.level.pathfinder.*;
import net.minecraft.world.phys.*;
import net.minecraft.world.phys.shapes.*;

public class SurroundingsFamily {
  static final int MOBS = 1300, TICKS = 20, LAPS = 14, STEPS = 6;

  /** Looks blocks up through chunks as the server's level does, and keeps count of what that leaves behind: a chunk not among the last four asked for is marked as used. */
  static class Land extends MovementFamily.Land {
    long[] last;
    PathFamily.Chunks source;
    @Override public net.minecraft.server.level.ServerChunkCache getChunkSource() { return source; }
    long marks;
    LevelChunk ask(int x, int z, boolean mark) {
      long key = ChunkPos.asLong(x, z);
      for (long k : last) if (k == key) return (LevelChunk) super.getChunkForCollisions(x, z);
      if (mark) marks = marks * 31 + key;
      System.arraycopy(last, 0, last, 1, 3);
      last[0] = key;
      return (LevelChunk) super.getChunkForCollisions(x, z);
    }
    @Override public BlockGetter getChunkForCollisions(int x, int z) { return ask(x, z, false); }
    @Override public LevelChunk getChunk(int x, int z) { return ask(x, z, true); }
    @Override public boolean hasChunk(int x, int z) { return super.getChunkForCollisions(x, z) != null; }
    @Override public BlockState getBlockState(BlockPos p) { return isOutsideBuildHeight(p) ? Blocks.VOID_AIR.defaultBlockState() : getChunkAt(p).getBlockState(p); }
    @Override public net.minecraft.world.level.material.FluidState getFluidState(BlockPos p) { return isOutsideBuildHeight(p) ? net.minecraft.world.level.material.Fluids.EMPTY.defaultFluidState() : getChunkAt(p).getFluidState(p); }
  }

  /** Keeps what blocks do to it. */
  static class Mob extends MovementFamily.Mob {
    long felt;
    @Override public boolean hurt(net.minecraft.world.damagesource.DamageSource s, float by) { felt = felt * 31 + Float.floatToIntBits(by); return true; }
    @Override public void makeStuckInBlock(BlockState s, Vec3 v) { felt = felt * 31 + v.hashCode(); }
    @Override public boolean fireImmune() { return true; }
  }

  static boolean hot(BlockState s) { return s.is(net.minecraft.tags.BlockTags.FIRE) || s.is(Blocks.LAVA); }

  public static void main(String[] a) throws Throwable {
    java.io.PrintStream out = System.out;
    Land l = MovementFamily.land(Land.class, Path.of(a[1]));
    l.source = TrackingFamily.blank(PathFamily.Chunks.class);
    l.source.land = l;
    l.last = new long[] { Long.MAX_VALUE, Long.MAX_VALUE, Long.MAX_VALUE, Long.MAX_VALUE };
    LightingFamily.World w = l.world;
    MethodHandles.Lookup in = MethodHandles.privateLookupIn(Entity.class, MethodHandles.lookup()), nodes = MethodHandles.privateLookupIn(WalkNodeEvaluator.class, MethodHandles.lookup());
    MethodHandle fluid = in.unreflect(MovementFamily.open(Entity.class.getDeclaredMethod("updateFluidHeightAndDoFluidPushing")));
    MethodHandle inside = in.unreflect(MovementFamily.open(Entity.class.getDeclaredMethod("checkInsideBlocks")));
    TrackingFamily.set(l, Level.class, "damageSources", TrackingFamily.blank(net.minecraft.world.damagesource.DamageSources.class));
    MethodHandle beside = nodes.unreflect(MovementFamily.open(WalkNodeEvaluator.class.getDeclaredMethod("checkNeighbourBlocks", PathfindingContext.class, int.class, int.class, int.class, PathType.class)));
    // Entity.move asks this itself; with the drop-in, what it calls instead
    MethodHandle fire = MethodHandles.lookup().findStatic(SurroundingsFamily.class, "stock", MethodType.methodType(boolean.class, Level.class, AABB.class, Predicate.class, Entity.class));
    try {
      Class<?> around = Class.forName("net.minecraft.world.entity.HyperAround");
      fire = MethodHandles.privateLookupIn(around, MethodHandles.lookup()).findStatic(around, "noneMatch", fire.type());
    } catch (ClassNotFoundException stock) { }
    PathfindingContext path = TrackingFamily.blank(PathfindingContext.class);
    TrackingFamily.set(path, PathfindingContext.class, "level", l);
    TrackingFamily.set(path, PathfindingContext.class, "mutablePos", new BlockPos.MutableBlockPos());

    Path store = Files.createTempDirectory("poi");
    PoiManager points = new PoiManager(new RegionStorageInfo("bench", Level.OVERWORLD, "poi"), store, null, false, RegistryAccess.EMPTY, null, l);
    Random place = new Random(5);
    List<Holder.Reference<PoiType>> types = BuiltInRegistries.POINT_OF_INTEREST_TYPE.holders().toList();
    for (int i = 0; i < 120; i++) points.add(new BlockPos(place.nextInt(LightingFamily.SIDE * 16), 40 + place.nextInt(80), place.nextInt(LightingFamily.SIDE * 16)), types.get(place.nextInt(types.size())));

    double[][] sizes = { { 0.6, 1.95 }, { 0.9, 1.4 }, { 0.9, 0.9 }, { 0.4, 0.7 }, { 1.4, 0.9 } };
    BlockState[] placed = { Blocks.WATER.defaultBlockState(), Blocks.FIRE.defaultBlockState(), Blocks.LAVA.defaultBlockState(), Blocks.CACTUS.defaultBlockState(), Blocks.SWEET_BERRY_BUSH.defaultBlockState(), Blocks.COBWEB.defaultBlockState(), Blocks.AIR.defaultBlockState(), Blocks.STONE.defaultBlockState(), Blocks.OAK_SLAB.defaultBlockState().setValue(SlabBlock.WATERLOGGED, true) };
    Mob[] mobs = new Mob[MOBS];
    double[] sx = new double[MOBS], sy = new double[MOBS], sz = new double[MOBS];
    for (int i = 0; i < MOBS; i++) {
      mobs[i] = MovementFamily.mob(Mob.class, l, i + 1);
      TrackingFamily.set(mobs[i], Entity.class, "dimensions", EntityDimensions.scalable((float) sizes[i % 5][0], (float) sizes[i % 5][1]));
      MovementFamily.open(Entity.class.getDeclaredField("eyeHeight")).setFloat(mobs[i], (float) sizes[i % 5][1] * 0.85F);
      for (Field f : Entity.class.getDeclaredFields()) if (f.getName().equals("forgeFluidTypeHeight")) TrackingFamily.set(mobs[i], Entity.class, f.getName(), new it.unimi.dsi.fastutil.objects.Object2DoubleArrayMap<>());
      sx[i] = 20 + place.nextDouble() * (LightingFamily.SIDE * 16 - 40);
      sz[i] = 20 + place.nextDouble() * (LightingFamily.SIDE * 16 - 40);
      BlockPos.MutableBlockPos p = new BlockPos.MutableBlockPos();
      int top = 319;
      while (top > -60 && w.getBlockState(p.set(sx[i], top, sz[i])).isAir()) top--;
      sy[i] = top + 1 - (i % 9 == 0 ? 2 : 0);
    }
    // NeoForge's own mod registers the kinds of fluid; no mod runs here
    kind(net.neoforged.neoforge.common.NeoForgeMod.EMPTY_TYPE, net.neoforged.neoforge.fluids.FluidType.Properties.create().motionScale(1).canPushEntity(false).pathType(null).adjacentPathType(null));
    kind(net.neoforged.neoforge.common.NeoForgeMod.WATER_TYPE, net.neoforged.neoforge.fluids.FluidType.Properties.create());
    kind(net.neoforged.neoforge.common.NeoForgeMod.LAVA_TYPE, net.neoforged.neoforge.fluids.FluidType.Properties.create().motionScale(0.0023333333333333335).pathType(PathType.LAVA).adjacentPathType(null));
    MethodHandle collide = in.unreflect(MovementFamily.open(Entity.class.getDeclaredMethod("collide", Vec3.class)));
    for (int i = 0; i < MOBS; i++) { // creatures walk before they ask: this loads all the movement code
      MovementFamily.put(mobs[i], sizes[i % 5], sx[i], sy[i], sz[i]);
      Vec3 fell = (Vec3) collide.invokeExact((Entity) mobs[i], new Vec3(0.1, -0.1, 0.1));
    }
    Predicate<BlockState> hot = SurroundingsFamily::hot;
    // then every other creature stands in tall grass and cobweb, and only what its own body is in is asked
    for (boolean grass : new boolean[] { false, true }) {
      if (grass) for (int i = 0; i < MOBS; i += 2) for (int k = 0; k < 3; k++) {
        ChunkAccess c = w.at((int) sx[i] >> 4, (int) sz[i] >> 4);
        int y = floor(sy[i]) + k;
        if (c != null) c.getSection(c.getSectionIndex(y)).setBlockState((int) sx[i] & 15, y & 15, (int) sz[i] & 15, (k == 0 ? Blocks.COBWEB : Blocks.SHORT_GRASS).defaultBlockState());
      }
      Meter m = null;
      Set<String> digests = new HashSet<>();
      long[] found = new long[7];
      for (int lap = 0; lap < LAPS; lap++) {
        if (lap <= LAPS / 2) m = new Meter();
        Random r = new Random(5);
        Arrays.fill(found, 0);
        long seen = 1;
        l.marks = 0;
        Arrays.fill(l.last, Long.MAX_VALUE);
        List<Object[]> undo = new ArrayList<>();
        for (Mob e : mobs) { e.setDeltaMovement(Vec3.ZERO); e.felt = 0; }
        m.start();
        for (int t = 0; t < TICKS; t++) {
          for (int i = 0; i < MOBS; i++) {
            Mob e = mobs[i];
            double x = sx[i] + t * 0.13, y = sy[i] + (t & 3) * 0.2, z = sz[i] - t * 0.11;
            MovementFamily.put(e, sizes[i % 5], x, y, z);
            fluid.invokeExact((Entity) e);
            Vec3 v = e.getDeltaMovement();
            if (v != Vec3.ZERO) { found[0]++; seen = seen * 31 + v.hashCode(); e.setDeltaMovement(Vec3.ZERO); }
            boolean none = (boolean) fire.invokeExact((Level) l, e.getBoundingBox().deflate(1.0E-6), hot, (Entity) e);
            if (!none) found[1]++;
            inside.invokeExact((Entity) e);
            if (e.felt != 0) { found[5]++; seen = seen * 31 + e.felt; e.felt = 0; }
            if (e.isInWall()) { found[6]++; seen = seen * 31 + 3; }
            seen = seen * 31 + (none ? 1 : 2);
            int bx = floor(x), by = floor(y), bz = floor(z);
            for (int k = 0; k < (grass ? 0 : STEPS); k++) {
              PathType got = (PathType) beside.invokeExact(path, bx + k, by - (k & 1), bz - k, PathType.WALKABLE);
              if (got != PathType.WALKABLE) found[2]++;
              seen = seen * 31 + got.ordinal();
            }
            VoxelShape own = Shapes.create(e.getBoundingBox());
            for (int k = 0; k < (grass ? 0 : 2); k++) {
              boolean over = Shapes.joinIsNotEmpty(Shapes.block().move(bx + k, by, bz), own, BooleanOp.AND);
              if (over) found[3]++;
              seen = seen * 31 + (over ? 1 : 2);
            }
            if (!grass && (i + t) % 40 == 0) {
              int[] n = { 0 };
              Holder<PoiType> want = types.get((i + t) / 40 % types.size());
              points.getInRange(h -> h == want || h == types.get(0), new BlockPos(bx, by, bz), 48, PoiManager.Occupancy.ANY).forEach(p -> n[0] = n[0] * 31 + p.getPos().hashCode());
              if (n[0] != 0) found[4]++;
              seen = seen * 31 + n[0];
            }
          }
          for (int i = 0; i < 20; i++) { // blocks change next to mobs
            MovementFamily.Mob e = mobs[r.nextInt(MOBS)];
            BlockPos p = BlockPos.containing(e.getX() + r.nextInt(3) - 1, e.getY() - 1 + r.nextInt(3), e.getZ() + r.nextInt(3) - 1);
            ChunkAccess c = w.at(p.getX() >> 4, p.getZ() >> 4);
            if (c == null || p.getY() < -64 || p.getY() > 319) continue;
            undo.add(new Object[] { p, c.getSection(c.getSectionIndex(p.getY())).setBlockState(p.getX() & 15, p.getY() & 15, p.getZ() & 15, placed[r.nextInt(placed.length)]) });
          }
        }
        m.stop();
        Collections.reverse(undo);
        for (Object[] u : undo) {
          BlockPos p = (BlockPos) u[0];
          ChunkAccess c = w.at(p.getX() >> 4, p.getZ() >> 4);
          c.getSection(c.getSectionIndex(p.getY())).setBlockState(p.getX() & 15, p.getY() & 15, p.getZ() & 15, (BlockState) u[1]);
        }
        digests.add(Long.toHexString(seen * 31 + l.marks));
      }
      for (long n : found) if (n == 0 && !grass) throw new Error("a question never found anything: " + Arrays.toString(found));
      System.err.println("found: pushed, burning, worried, overlapping, points, touched, in a wall " + Arrays.toString(found));
      m.print(grass ? "entity-tick.standing-in-grass" : "entity-tick.surroundings", MOBS * TICKS, digests.size() == 1 ? digests.iterator().next() : "CHANGED-BETWEEN-LAPS");
    }
    System.exit(0);
  }

  static boolean stock(Level l, AABB b, Predicate<BlockState> test, Entity e) { return l.getBlockStatesIfLoaded(b).noneMatch(test); }

  static void kind(Object holder, net.neoforged.neoforge.fluids.FluidType.Properties p) throws Exception {
    TrackingFamily.set(holder, net.neoforged.neoforge.registries.DeferredHolder.class, "holder", Holder.direct(new net.neoforged.neoforge.fluids.FluidType(p)));
  }

  static int floor(double v) { return (int) Math.floor(v); }
}
