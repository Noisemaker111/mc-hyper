// "Is there room in this box?" (CollisionGetter.noCollision) over real chunks of a saved region: items lying on the ground and stuck in blocks ask it every tick, players for the
// pose they could take, natural spawning for bodies that do not exist yet. Blocks change between, and once a lap every section is a new one, as when creatures come to new land.
// See "Adding a family" in agent/README.md.
import java.lang.reflect.Field;
import java.nio.file.Path;
import java.util.*;
import net.minecraft.core.*;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.level.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.phys.*;

public class RoomFamily {
  static final int BODIES = 1300, TICKS = 40, LAPS = 14;

  public static void main(String[] a) throws Throwable {
    java.io.PrintStream out = System.out;
    SurroundingsFamily.Land l = MovementFamily.land(SurroundingsFamily.Land.class, Path.of(a[1]));
    l.source = TrackingFamily.blank(PathFamily.Chunks.class);
    l.source.land = l;
    l.last = new long[4];
    LightingFamily.World w = l.world;
    SurroundingsFamily.kind(net.neoforged.neoforge.common.NeoForgeMod.EMPTY_TYPE, net.neoforged.neoforge.fluids.FluidType.Properties.create().motionScale(1).canPushEntity(false).pathType(null).adjacentPathType(null));
    SurroundingsFamily.kind(net.neoforged.neoforge.common.NeoForgeMod.WATER_TYPE, net.neoforged.neoforge.fluids.FluidType.Properties.create());
    SurroundingsFamily.kind(net.neoforged.neoforge.common.NeoForgeMod.LAVA_TYPE, net.neoforged.neoforge.fluids.FluidType.Properties.create().motionScale(0.0023333333333333335).pathType(net.minecraft.world.level.pathfinder.PathType.LAVA).adjacentPathType(null));
    double[][] sizes = { { 0.25, 0.25 }, { 0.25, 0.25 }, { 0.6, 1.8 }, { 1.4, 1.4 }, { 0.6, 1.95 }, { 4.0, 4.0 } };
    BlockState[] placed = { Blocks.STONE.defaultBlockState(), Blocks.OAK_FENCE.defaultBlockState(), Blocks.AIR.defaultBlockState(), Blocks.OAK_SLAB.defaultBlockState(), Blocks.WATER.defaultBlockState(), Blocks.SHORT_GRASS.defaultBlockState(), Blocks.MOVING_PISTON.defaultBlockState(), Blocks.WHITE_CARPET.defaultBlockState() };
    Random place = new Random(5);
    MovementFamily.Mob[] bodies = new MovementFamily.Mob[BODIES + 40];
    double[] sx = new double[bodies.length], sy = new double[bodies.length], sz = new double[bodies.length];
    for (int i = 0; i < bodies.length; i++) {
      boolean boat = i >= BODIES;
      bodies[i] = boat ? MovementFamily.mob(MovementFamily.Boat.class, l, i + 1) : MovementFamily.mob(MovementFamily.Mob.class, l, i + 1);
      sx[i] = boat ? sx[i - BODIES] + 0.4 : 20 + place.nextDouble() * (LightingFamily.SIDE * 16 - 40);
      sz[i] = boat ? sz[i - BODIES] + 0.3 : 20 + place.nextDouble() * (LightingFamily.SIDE * 16 - 40);
      BlockPos.MutableBlockPos p = new BlockPos.MutableBlockPos();
      int top = 319;
      while (top > -60 && w.getBlockState(p.set(sx[i], top, sz[i])).isAir()) top--;
      sy[i] = top + 1 - (i % 7 == 0 ? 0.4 : 0);
      MovementFamily.put(bodies[i], sizes[i % sizes.length], sx[i], sy[i], sz[i]);
      if (boat) l.sections.getOrCreateSection(MovementFamily.section(sx[i], sy[i], sz[i])).add(bodies[i]);
    }
    MovementFamily.open(Entity.class.getDeclaredMethod("collide", Vec3.class)).invoke(bodies[0], new Vec3(0.1, -0.1, 0.1)); // creatures walk before items fall: this loads all the movement code
    Field states = MovementFamily.open(LevelChunkSection.class.getDeclaredField("states"));
    Set<LevelChunkSection> about = Collections.newSetFromMap(new IdentityHashMap<>());
    for (int i = 0; i < BODIES; i++) for (int k = 0; k < 8; k++) {
      LevelChunk c = (LevelChunk) l.getChunkForCollisions((int) sx[i] + (k & 1) * 4 - 2 >> 4, (int) sz[i] + (k >> 1 & 1) * 4 - 2 >> 4);
      int y = c == null ? -1 : c.getSectionIndex((int) sy[i] + (k >> 2) * 5 - 2);
      if (y >= 0 && y < c.getSections().length && !c.getSection(y).hasOnlyAir()) about.add(c.getSection(y));
    }
    Meter m = null;
    Set<String> digests = new HashSet<>();
    long[] found = new long[2];
    for (int lap = 0; lap < LAPS; lap++) {
      if (lap <= LAPS / 2) m = new Meter();
      for (LevelChunkSection s : about) states.set(s, again(s.getStates()));
      Random r = new Random(5);
      List<Object[]> undo = new ArrayList<>();
      long seen = 1;
      l.marks = 0;
      Arrays.fill(l.last, Long.MAX_VALUE);
      m.start();
      for (int t = 0; t < TICKS; t++) {
        for (int i = 0; i < BODIES; i++) {
          double[] s = sizes[i % sizes.length];
          MovementFamily.put(bodies[i], s, sx[i] + t * 0.03, sy[i], sz[i] - t * 0.02);
          boolean free = l.noCollision(i % sizes.length > 3 ? null : bodies[i], bodies[i].getBoundingBox().deflate(1.0E-7));
          found[free ? 0 : 1]++;
          seen = seen * 31 + (free ? 1 : 2);
        }
        for (int i = 0; i < 20; i++) { // blocks change next to them
          MovementFamily.Mob e = bodies[r.nextInt(BODIES)];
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
    System.setOut(out);
    if (found[0] == 0 || found[1] == 0) throw new Error("a question never found anything: " + Arrays.toString(found));
    System.err.println("found: room, no room " + Arrays.toString(found));
    m.print("entity-tick.free-space", BODIES * TICKS, digests.size() == 1 ? digests.iterator().next() : "CHANGED-BETWEEN-LAPS");
    System.exit(0);
  }

  /** The same blocks in a container of its own, as after a chunk was loaded again. */
  static PalettedContainer<BlockState> again(PalettedContainer<BlockState> of) {
    PalettedContainer<BlockState> got = new PalettedContainer<>(Block.BLOCK_STATE_REGISTRY, Blocks.AIR.defaultBlockState(), PalettedContainer.Strategy.SECTION_STATES);
    for (int i = 0; i < 4096; i++) got.getAndSetUnchecked(i & 15, i >> 8, i >> 4 & 15, of.get(i & 15, i >> 8, i >> 4 & 15));
    return got;
  }
}
