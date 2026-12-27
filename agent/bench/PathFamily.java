// The game's own search for a creature's way (PathFinder.findPath over a WalkNodeEvaluator), over real chunks of a saved region: creatures of several
// sizes and habits look for one or a few places near and far, on land, by water and in caves, with blocks changing between. See "Adding a family" in agent/README.md.
import java.util.*;
import net.minecraft.core.*;
import net.minecraft.server.level.*;
import net.minecraft.world.entity.*;
import net.minecraft.world.level.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.level.pathfinder.*;
import net.minecraft.world.phys.*;

public class PathFamily {
  static final int MOBS = 400, TICKS = 6, LAPS = 14;

  static class Chunks extends ServerChunkCache {
    MovementFamily.Land land;
    Chunks() { super(null, null, null, null, null, null, 0, 0, false, null, null, null); } // never run: allocated without it
    @Override public LightChunk getChunkForLighting(int x, int z) { return x < 0 || z < 0 || x >= LightingFamily.SIDE || z >= LightingFamily.SIDE ? null : land.chunks[z * LightingFamily.SIDE + x]; }
    @Override public LevelChunk getChunkNow(int x, int z) { return (LevelChunk) land.getChunkForCollisions(x, z); }
  }

  static class Land extends MovementFamily.Land {
    Chunks source;
    @Override public ServerChunkCache getChunkSource() { return source; }
  }

  static class Walker extends PathfinderMob {
    float up;
    int fall;
    Walker() { super(null, null); }
    @Override public float maxUpStep() { return up; }
    @Override public int getMaxFallDistance() { return fall; }
    @Override public net.minecraft.world.item.ItemStack getItemBySlot(EquipmentSlot s) { return net.minecraft.world.item.ItemStack.EMPTY; }
    @Override public boolean isDescending() { return false; }
  }

  public static void main(String[] a) throws Throwable {
    java.io.PrintStream out = System.out;
    Land l = MovementFamily.land(Land.class, java.nio.file.Path.of(a[1]));
    l.source = TrackingFamily.blank(Chunks.class);
    l.source.land = l;
    TrackingFamily.set(l, ServerLevel.class, "pathTypesByPosCache", new PathTypeCache());
    LightingFamily.World w = l.world;
    // NeoForge's own mod registers the kinds of fluid; no mod runs here
    SurroundingsFamily.kind(net.neoforged.neoforge.common.NeoForgeMod.EMPTY_TYPE, net.neoforged.neoforge.fluids.FluidType.Properties.create().motionScale(1).canPushEntity(false).pathType(null).adjacentPathType(null));
    SurroundingsFamily.kind(net.neoforged.neoforge.common.NeoForgeMod.WATER_TYPE, net.neoforged.neoforge.fluids.FluidType.Properties.create());
    SurroundingsFamily.kind(net.neoforged.neoforge.common.NeoForgeMod.LAVA_TYPE, net.neoforged.neoforge.fluids.FluidType.Properties.create().motionScale(0.0023333333333333335).pathType(PathType.LAVA).adjacentPathType(null));
    double[][] sizes = { { 0.6, 1.95, 0.6, 3 }, { 0.9, 1.4, 1.0, 6 }, { 0.9, 0.9, 0.6, 3 }, { 0.4, 0.7, 0.0, 4 }, { 1.4, 2.7, 1.0, 66 } }; // the last is an iron golem, which drops as far as its health allows
    BlockState[] placed = { Blocks.WATER.defaultBlockState(), Blocks.FIRE.defaultBlockState(), Blocks.OAK_FENCE.defaultBlockState(), Blocks.CACTUS.defaultBlockState(), Blocks.OAK_DOOR.defaultBlockState(), Blocks.AIR.defaultBlockState(), Blocks.STONE.defaultBlockState(), Blocks.OAK_SLAB.defaultBlockState(), Blocks.OAK_TRAPDOOR.defaultBlockState(), Blocks.HONEY_BLOCK.defaultBlockState(),
      Blocks.OAK_STAIRS.defaultBlockState(), Blocks.RED_BED.defaultBlockState(), Blocks.WHITE_CARPET.defaultBlockState(), Blocks.CHEST.defaultBlockState(), Blocks.COBBLESTONE_WALL.defaultBlockState(), Blocks.LANTERN.defaultBlockState(), Blocks.POWDER_SNOW.defaultBlockState(), Blocks.SCAFFOLDING.defaultBlockState() };
    Walker[] mobs = new Walker[MOBS];
    PathFinder[] finders = new PathFinder[MOBS];
    double[] sx = new double[MOBS], sy = new double[MOBS], sz = new double[MOBS];
    Random place = new Random(5);
    for (int i = 0; i < MOBS; i++) {
      Walker e = mobs[i] = TrackingFamily.entity(Walker.class, EntityType.ZOMBIE, i + 1);
      double[] s = sizes[i % 5];
      TrackingFamily.set(e, Entity.class, "level", l);
      TrackingFamily.set(e, Entity.class, "dimensions", EntityDimensions.scalable((float) s[0], (float) s[1]));
      TrackingFamily.set(e, Mob.class, "pathfindingMalus", new EnumMap<>(PathType.class));
      e.up = (float) s[2];
      e.fall = (int) s[3];
      if (i % 3 == 0) e.setPathfindingMalus(PathType.WATER, -1);
      if (i % 4 == 0) { e.setPathfindingMalus(PathType.DANGER_FIRE, 16); e.setPathfindingMalus(PathType.DAMAGE_FIRE, -1); }
      WalkNodeEvaluator n = new WalkNodeEvaluator();
      n.setCanPassDoors(i % 7 != 0);
      n.setCanOpenDoors(i % 2 == 0);
      n.setCanFloat(i % 5 != 1);
      n.setCanWalkOverFences(i % 11 == 0);
      finders[i] = new PathFinder(n, i % 6 == 0 ? 560 : 256);
      sx[i] = 64 + place.nextDouble() * (LightingFamily.SIDE * 16 - 128);
      sz[i] = 64 + place.nextDouble() * (LightingFamily.SIDE * 16 - 128);
      BlockPos.MutableBlockPos p = new BlockPos.MutableBlockPos();
      int top = 319;
      while (top > -60 && w.getBlockState(p.set(sx[i], top, sz[i])).isAir()) top--;
      if (i % 8 == 0) { // in a cave, where there is one
        int under = top - 6;
        while (under > -60 && !(w.getBlockState(p.set(sx[i], under, sz[i])).isAir() && !w.getBlockState(p.set(sx[i], under - 1, sz[i])).isAir())) under--;
        if (under > -60) top = under - 1;
      }
      sy[i] = top + 1 - (i % 9 == 0 ? 1 : 0);
      e.setPosRaw(sx[i], sy[i], sz[i]);
      e.setBoundingBox(new AABB(sx[i] - s[0] / 2, sy[i], sz[i] - s[0] / 2, sx[i] + s[0] / 2, sy[i] + s[1], sz[i] + s[0] / 2));
    }
    java.lang.reflect.Method collide = MovementFamily.open(Entity.class.getDeclaredMethod("collide", Vec3.class));
    for (Walker e : mobs) collide.invoke(e, new Vec3(0.1, -0.1, 0.1)); // creatures walk before they ask: this loads all the movement code
    Meter m = null;
    Set<String> digests = new HashSet<>();
    long[] found = new long[4];
    for (int lap = 0; lap < LAPS; lap++) {
      if (lap <= LAPS / 2) m = new Meter();
      Random r = new Random(5);
      Arrays.fill(found, 0);
      long seen = 1;
      List<Object[]> undo = new ArrayList<>();
      m.start();
      for (int t = 0; t < TICKS; t++) {
        for (int i = 0; i < MOBS; i++) {
          Walker e = mobs[i];
          double x = sx[i] + t * 0.63, y = sy[i], z = sz[i] - t * 0.41;
          double[] s = sizes[i % 5];
          e.setPosRaw(x, y, z);
          e.setBoundingBox(new AABB(x - s[0] / 2, y, z - s[0] / 2, x + s[0] / 2, y + s[1], z + s[0] / 2));
          e.setOnGround(t % 5 != 4);
          int far = i % 6 == 0 ? 35 : 16, about = i % 3 == 0 ? 30 : 10;
          Set<BlockPos> to = new LinkedHashSet<>();
          for (int k = i % 10 == 0 ? 5 : 1; k > 0; k--) {
            int tx = (int) x + r.nextInt(about * 2 + 1) - about, tz = (int) z + r.nextInt(about * 2 + 1) - about, ty = (int) y + 8;
            BlockPos.MutableBlockPos p = new BlockPos.MutableBlockPos();
            while (ty > y - 12 && w.getBlockState(p.set(tx, ty - 1, tz)).isAir()) ty--;
            to.add(new BlockPos(tx, ty, tz));
          }
          BlockPos at = e.blockPosition();
          int reach = far + 8;
          net.minecraft.world.level.pathfinder.Path got = finders[i].findPath(new PathNavigationRegion(l, at.offset(-reach, -reach, -reach), at.offset(reach, reach, reach)), e, to, far, i % 4, 1.0F);
          if (got == null) { found[3]++; seen = seen * 31 + 5; continue; }
          found[got.canReach() ? 0 : 1]++;
          if (to.size() > 1) found[2]++;
          seen = seen * 31 + got.getTarget().hashCode() + (got.canReach() ? 1 : 0);
          for (int k = 0; k < got.getNodeCount(); k++) {
            Node o = got.getNode(k);
            seen = (seen ^ o.hashCode() ^ (long) Float.floatToIntBits(o.g) << 20 ^ (long) Float.floatToIntBits(o.f) << 9 ^ Float.floatToIntBits(o.costMalus)) * 0x100000001b3L + o.type.ordinal() + Float.floatToIntBits(o.walkedDistance) + o.heapIdx;
          }
        }
        for (int i = 0; i < 120; i++) { // blocks change in the way
          Walker e = mobs[r.nextInt(MOBS)];
          BlockPos p = BlockPos.containing(e.getX() + r.nextInt(9) - 4, e.getY() - 1 + r.nextInt(3), e.getZ() + r.nextInt(9) - 4);
          ChunkAccess c = w.at(p.getX() >> 4, p.getZ() >> 4);
          if (c == null || p.getY() < -64 || p.getY() > 319) continue;
          undo.add(new Object[] { p, put(l, c, p, placed[r.nextInt(placed.length)]) });
        }
      }
      m.stop();
      Collections.reverse(undo);
      for (Object[] u : undo) put(l, w.at(((BlockPos) u[0]).getX() >> 4, ((BlockPos) u[0]).getZ() >> 4), (BlockPos) u[0], (BlockState) u[1]);
      digests.add(Long.toHexString(seen));
    }
    System.setOut(out);
    System.err.println("found: reached, came near, chose among several, none " + Arrays.toString(found));
    for (int i = 0; i < 3; i++) if (found[i] == 0) throw new Error("a question never found anything: " + Arrays.toString(found));
    m.print("entity-tick.path-search", MOBS * TICKS, digests.size() == 1 ? digests.iterator().next() : "CHANGED-BETWEEN-LAPS");
    System.exit(0);
  }

  static BlockState put(Land l, ChunkAccess c, BlockPos p, BlockState s) {
    l.getPathTypeCache().invalidate(p);
    return c.getSection(c.getSectionIndex(p.getY())).setBlockState(p.getX() & 15, p.getY() & 15, p.getZ() & 15, s);
  }
}
