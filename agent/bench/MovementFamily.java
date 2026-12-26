// The game's own Entity.collide and Entity.checkSupportingBlock over real chunks of a saved region: mobs of several sizes and step heights walk,
// fall and jump on the surface among solid entities (boats), with blocks changing under them. See "Adding a family" in agent/README.md.
import java.lang.invoke.*;
import java.lang.reflect.*;
import java.nio.file.Path;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.*;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.util.profiling.InactiveProfiler;
import net.minecraft.world.entity.*;
import net.minecraft.world.level.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.border.WorldBorder;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.level.entity.*;
import net.minecraft.world.phys.*;

public class MovementFamily {
  static final int MOBS = 1300, BOATS = 40, TICKS = 40, LAPS = 14;

  static class Land extends ServerLevel {
    LightingFamily.World world;
    LevelChunk[] chunks;
    EntitySectionStorage<Entity> sections;
    LevelEntityGetter<Entity> getter;
    WorldBorder border;
    Land() { super(null, null, null, null, null, null, null, false, 0, null, false, null); } // never run: allocated without it
    @Override public BlockGetter getChunkForCollisions(int x, int z) { return x < 0 || z < 0 || x >= LightingFamily.SIDE || z >= LightingFamily.SIDE ? null : chunks[z * LightingFamily.SIDE + x]; }
    @Override public BlockState getBlockState(BlockPos p) { return world.getBlockState(p); }
    @Override public net.minecraft.world.level.material.FluidState getFluidState(BlockPos p) { return world.getFluidState(p); }
    @Override public WorldBorder getWorldBorder() { return border; }
    @Override public int getHeight() { return LightingFamily.HEIGHT; }
    @Override public int getMinBuildHeight() { return LightingFamily.MIN_Y; }
    @Override public LevelEntityGetter<Entity> getEntities() { return getter; }
  }

  static class Mob extends Interaction {
    float up;
    Mob() { super(null, null); }
    @Override public float maxUpStep() { return up; }
    @Override public boolean isDescending() { return false; }
  }

  static class Boat extends Mob { @Override public boolean canBeCollidedWith() { return true; } }

  static <T extends Mob> T mob(Class<T> c, Land l, int id) throws Exception {
    T e = TrackingFamily.entity(c, EntityType.INTERACTION, id);
    TrackingFamily.set(e, Entity.class, "level", l);
    TrackingFamily.set(e, Entity.class, "mainSupportingBlockPos", Optional.empty());
    return e;
  }

  static long section(double x, double y, double z) { return SectionPos.asLong((int) Math.floor(x) >> 4, (int) Math.floor(y) >> 4, (int) Math.floor(z) >> 4); }

  static void boot() throws Exception {
    // NeoForge's build of the game asks which mods are installed: none
    for (Method m : Class.forName("net.neoforged.fml.loading.LoadingModList").getMethods()) if (m.getName().equals("of")) {
      Object[] none = new Object[m.getParameterCount()];
      for (int i = 0; i < none.length; i++) none[i] = m.getParameterTypes()[i] == Map.class ? Map.of() : List.of();
      m.invoke(null, none);
    }
    SharedConstants.tryDetectVersion();
    Bootstrap.bootStrap();
  }

  /** The game started, and a level over the saved region with no entities in it. */
  static <T extends Land> T land(Class<T> c, Path region) throws Exception {
    boot();
    LightingFamily.World w = LightingFamily.load(region);
    T l = TrackingFamily.blank(c);
    l.world = w;
    l.border = new WorldBorder();
    TrackingFamily.set(l, ServerLevel.class, "dragonParts", new it.unimi.dsi.fastutil.ints.Int2ObjectOpenHashMap<>());
    TrackingFamily.set(l, Level.class, "profiler", (java.util.function.Supplier<Object>) () -> InactiveProfiler.INSTANCE);
    l.chunks = new LevelChunk[w.chunks.length];
    for (int i = 0; i < l.chunks.length; i++) {
      LevelChunk k = l.chunks[i] = TrackingFamily.blank(LevelChunk.class);
      TrackingFamily.set(k, ChunkAccess.class, "sections", w.chunks[i].getSections());
      TrackingFamily.set(k, ChunkAccess.class, "levelHeightAccessor", LightingFamily.HEIGHTS);
      TrackingFamily.set(k, LevelChunk.class, "level", l);
    }
    l.sections = new EntitySectionStorage<>(Entity.class, k -> Visibility.TICKING);
    l.getter = new LevelEntityGetterAdapter<>(new EntityLookup<>(), l.sections);
    return l;
  }

  public static void main(String[] a) throws Throwable {
    java.io.PrintStream out = System.out;
    Land l = land(Land.class, Path.of(a[1]));
    LightingFamily.World w = l.world;
    MethodHandles.Lookup in = MethodHandles.privateLookupIn(Entity.class, MethodHandles.lookup());
    MethodHandle collide = in.unreflect(open(Entity.class.getDeclaredMethod("collide", Vec3.class))), ground = in.unreflect(open(Entity.class.getDeclaredMethod("checkSupportingBlock", boolean.class, Vec3.class)));
    VarHandle under = in.findVarHandle(Entity.class, "mainSupportingBlockPos", Optional.class), onGround = in.findVarHandle(Entity.class, "onGround", boolean.class);
    double[][] sizes = { { 0.6, 1.95, 0.6 }, { 0.9, 1.4, 1.0 }, { 0.9, 0.9, 0.6 }, { 0.4, 0.7, 0.0 }, { 1.4, 0.9, 1.0 } };
    BlockState[] placed = { Blocks.STONE.defaultBlockState(), Blocks.OAK_FENCE.defaultBlockState(), Blocks.AIR.defaultBlockState(), Blocks.OAK_SLAB.defaultBlockState(), Blocks.GLASS.defaultBlockState(), Blocks.SHORT_GRASS.defaultBlockState(), Blocks.MOVING_PISTON.defaultBlockState() };
    Mob[] mobs = new Mob[MOBS + BOATS];
    double[] sx = new double[mobs.length], sy = new double[mobs.length], sz = new double[mobs.length];
    long[] at = new long[mobs.length];
    Random place = new Random(5);
    for (int i = 0; i < mobs.length; i++) {
      mobs[i] = i < MOBS ? mob(Mob.class, l, i + 1) : mob(Boat.class, l, i + 1);
      mobs[i].up = (float) sizes[i % sizes.length][2];
      boolean near = i >= MOBS; // a boat floats beside a mob
      sx[i] = near ? sx[i - MOBS] + 1.5 : 20 + place.nextDouble() * (LightingFamily.SIDE * 16 - 40);
      sz[i] = near ? sz[i - MOBS] + 0.3 : 20 + place.nextDouble() * (LightingFamily.SIDE * 16 - 40);
      BlockPos.MutableBlockPos p = new BlockPos.MutableBlockPos();
      int top = 319;
      while (top > -60 && w.getBlockState(p.set(sx[i], top, sz[i])).isAir()) top--;
      sy[i] = top + 1;
      put(mobs[i], sizes[i % sizes.length], sx[i], sy[i], sz[i]);
      l.sections.getOrCreateSection(at[i] = section(sx[i], sy[i], sz[i])).add(mobs[i]);
    }
    Meter m = null;
    Set<String> digests = new HashSet<>();
    for (int lap = 0; lap < LAPS; lap++) {
      if (lap <= LAPS / 2) m = new Meter();
      Random r = new Random(5);
      double[] vy = new double[MOBS];
      double[] vx = new double[MOBS], vz = new double[MOBS];
      for (int i = 0; i < MOBS; i++) {
        vx[i] = (r.nextDouble() - 0.5) * 0.5;
        vz[i] = i % 11 == 0 ? 0 : (r.nextDouble() - 0.5) * 0.5;
        put(mobs[i], sizes[i % sizes.length], sx[i], sy[i], sz[i]);
        onGround.set((Entity) mobs[i], false);
      }
      long seen = 1;
      List<Object[]> undo = new ArrayList<>();
      m.start();
      for (int t = 0; t < TICKS; t++) {
        for (int i = 0; i < MOBS; i++) {
          Mob e = mobs[i];
          vy[i] = e.onGround() && (i + t) % 17 == 0 ? 0.42 : (vy[i] - 0.08) * 0.98;
          Vec3 v = new Vec3(vx[i], vy[i], vz[i]), got = (Vec3) collide.invokeExact((Entity) e, v);
          double x = e.getX() + got.x, y = e.getY() + got.y, z = e.getZ() + got.z;
          put(e, sizes[i % sizes.length], x, y, z);
          boolean landed = got.y != v.y && v.y < 0;
          onGround.set((Entity) e, landed);
          ground.invokeExact((Entity) e, landed, got);
          Optional<?> b = (Optional<?>) under.get((Entity) e);
          seen = (seen ^ Double.doubleToLongBits(got.x) * 31 ^ Double.doubleToLongBits(got.y) * 961 ^ Double.doubleToLongBits(got.z)) * 0x100000001b3L + (b.isPresent() ? ((BlockPos) b.get()).asLong() : 7);
          if (got.y != v.y) vy[i] = 0;
          if (got.x != v.x) vx[i] = -vx[i];
          if (got.z != v.z) vz[i] = -vz[i];
          long now = section(x, y, z);
          if (now != at[i]) {
            l.sections.getSection(at[i]).remove(e);
            l.sections.getOrCreateSection(at[i] = now).add(e);
          }
        }
        for (int i = 0; i < 20; i++) { // blocks change next to mobs
          Mob e = mobs[r.nextInt(MOBS)];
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
      digests.add(Long.toHexString(seen));
    }
    System.setOut(out);
    m.print("entity-tick.movement", MOBS * TICKS, digests.size() == 1 ? digests.iterator().next() : "CHANGED-BETWEEN-LAPS");
  }

  static <T extends AccessibleObject> T open(T m) { m.setAccessible(true); return m; }

  static void put(Mob e, double[] s, double x, double y, double z) {
    e.setPosRaw(x, y, z);
    e.setBoundingBox(new AABB(x - s[0] / 2, y, z - s[0] / 2, x + s[0] / 2, y + s[1], z + s[0] / 2));
  }
}
