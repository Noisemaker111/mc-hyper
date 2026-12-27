// The game's own creatures with the goals the game gives them (Mob.registerGoals), ticked as Mob.serverAiStep does: GoalSelector.tick every other tick, only what runs between. A crowd of
// fourteen kinds hunts, flees, follows food and strolls over real chunks of a saved region among players and villagers, moved by a script. Paths are noted, not searched. Beside it, each by
// itself: who sees whom, a goat's search for a place to jump to, and a zombie's for eggs to break. See "Adding a family" in agent/README.md.
import java.lang.invoke.*;
import java.util.*;
import net.minecraft.core.*;
import net.minecraft.server.level.*;
import net.minecraft.util.RandomSource;
import net.minecraft.world.*;
import net.minecraft.world.entity.*;
import net.minecraft.world.entity.ai.behavior.*;
import net.minecraft.world.entity.ai.goal.*;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.*;
import net.minecraft.world.level.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.phys.*;

public class GoalFamily {
  static final int MOBS = 700, PLAYERS = 12, TICKS = 40, LAPS = 12;

  static long seen;
  static void saw(long v) { seen = seen * 0x100000001b3L ^ v; }

  /** Looks chunks up as the server's level does and keeps what that leaves behind: the last four asked for, and which were marked as used. */
  static class Land extends BrainFamily.Land {
    long[] at;
    long marks, asks;
    List<ServerPlayer> about;
    RegistryAccess registries;
    net.minecraft.server.ServerScoreboard board;
    @Override public LevelChunk getChunk(int x, int z) { return ask(x, z, true); }
    @Override public ChunkAccess getChunk(int x, int z, net.minecraft.world.level.chunk.status.ChunkStatus s, boolean load) { return ask(x, z, load); }
    LevelChunk ask(int x, int z, boolean load) {
      long key = ChunkPos.asLong(x, z);
      asks++;
      for (long k : at) if (k == key) return (LevelChunk) getChunkForCollisions(x, z);
      if (load) marks = marks * 31 + key;
      System.arraycopy(at, 0, at, 1, 3);
      at[0] = key;
      return (LevelChunk) getChunkForCollisions(x, z);
    }
    @Override public boolean hasChunk(int x, int z) { return getChunkForCollisions(x, z) != null; }
    @Override public boolean hasChunkAt(BlockPos p) { return hasChunk(p.getX() >> 4, p.getZ() >> 4); }
    @Override public BlockState getBlockState(BlockPos p) { if (isOutsideBuildHeight(p)) return Blocks.VOID_AIR.defaultBlockState(); LevelChunk c = getChunkAt(p); return c == null ? Blocks.AIR.defaultBlockState() : c.getBlockState(p); }
    @Override public net.minecraft.world.level.material.FluidState getFluidState(BlockPos p) { LevelChunk c = isOutsideBuildHeight(p) ? null : getChunkAt(p); return c == null ? net.minecraft.world.level.material.Fluids.EMPTY.defaultFluidState() : c.getFluidState(p); }
    @Override public List<ServerPlayer> players() { return about; }
    @Override public RegistryAccess registryAccess() { return registries; }
    @Override public net.minecraft.server.ServerScoreboard getScoreboard() { return board; }
    @Override public Difficulty getDifficulty() { return Difficulty.HARD; }
    @Override public DifficultyInstance getCurrentDifficultyAt(BlockPos p) { return new DifficultyInstance(Difficulty.HARD, 0, 0, 0); }
    @Override public boolean isDay() { return false; }
    @Override public boolean isNight() { return true; }
    @Override public boolean isThundering() { return false; }
    @Override public boolean isCloseToVillage(BlockPos p, int far) { saw(p.asLong()); return false; }
    @Override public int getMaxLocalRawBrightness(BlockPos p) { return 12; }
    @Override public float getLightLevelDependentMagicValue(BlockPos p) { return 0.5F; }
    @Override public net.minecraft.world.flag.FeatureFlagSet enabledFeatures() { return net.minecraft.world.flag.FeatureFlags.DEFAULT_FLAGS; }
    @Override public ServerChunkCache getChunkSource() { return source; }
    @Override public net.minecraft.world.level.dimension.DimensionType dimensionType() { return null; }
    @Override public java.util.function.Supplier<net.minecraft.util.profiling.ProfilerFiller> getProfilerSupplier() { return () -> net.minecraft.util.profiling.InactiveProfiler.INSTANCE; }
  }

  static class Chunks extends PathFamily.Chunks {
    @Override public void broadcast(Entity e, net.minecraft.network.protocol.Packet<?> p) { saw(e.getId() * 13L); }
    @Override public void broadcastAndSend(Entity e, net.minecraft.network.protocol.Packet<?> p) { saw(e.getId() * 17L); }
  }

  static class Harm extends net.minecraft.world.damagesource.DamageSources {
    net.minecraft.world.damagesource.DamageType kind;
    Harm() { super(null); } // never run: allocated without it
    @Override public net.minecraft.world.damagesource.DamageSource mobAttack(LivingEntity by) { return new net.minecraft.world.damagesource.DamageSource(Holder.direct(kind), by); }
  }

  static class Someone extends ServerPlayer {
    boolean watching, building;
    ItemStack holds;
    Someone() { super(null, null, null, null); } // never run: allocated without it
    @Override public boolean isSpectator() { return watching; }
    @Override public boolean isCreative() { return building; }
    @Override public ItemStack getItemBySlot(EquipmentSlot s) { return s == EquipmentSlot.MAINHAND ? holds : ItemStack.EMPTY; }
    @Override public ItemStack getMainHandItem() { return holds; }
    @Override public ItemStack getOffhandItem() { return ItemStack.EMPTY; }
    @Override public float getHealth() { return 20; }
    @Override public boolean isDeadOrDying() { return false; }
    @Override public boolean isAlive() { return true; }
    @Override public boolean isInvisible() { return false; }
    @Override public boolean isDiscrete() { return building; }
    @Override public boolean isSteppingCarefully() { return false; }
    @Override public boolean isSprinting() { return false; }
    @Override public net.minecraft.world.scores.PlayerTeam getTeam() { return null; }
    @Override public boolean isDescending() { return false; }
    @Override public boolean isSleeping() { return false; }
    @Override public boolean isCrouching() { return building; }
    @Override public boolean canBeSeenAsEnemy() { return !building && !watching; }
    @Override public boolean hurt(net.minecraft.world.damagesource.DamageSource s, float by) { saw(getId() * 31L + Float.floatToIntBits(by)); return false; }
  }

  /** Where to go is asked of it, and noted; the walk itself is PathFamily's. */
  static class Still extends net.minecraft.world.entity.ai.navigation.GroundPathNavigation {
    Still(net.minecraft.world.entity.Mob m, Level l) { super(m, l); }
    @Override public net.minecraft.world.level.pathfinder.Path createPath(BlockPos p, int near) { saw(p.asLong() + near); return null; }
    @Override public net.minecraft.world.level.pathfinder.Path createPath(Entity e, int near) { saw(e.getId()); return null; }
    /** What a jump asks: most places could be walked to, and are not jumped to. */
    @Override public net.minecraft.world.level.pathfinder.Path createPath(BlockPos p, int near, int far) { saw(p.asLong() + far); return p.hashCode() % 8 == 0 ? null : new net.minecraft.world.level.pathfinder.Path(List.of(), p, true); }
    @Override public boolean moveTo(net.minecraft.world.level.pathfinder.Path p, double speed) { return false; }
    @Override public boolean moveTo(double x, double y, double z, double speed) { saw(BlockPos.asLong((int) x, (int) y, (int) z)); return false; }
    @Override public boolean moveTo(Entity e, double speed) { saw(e.getId() * 7L); return false; }
  }

  static EntityType<?>[] kinds; // made once the game has started

  static net.minecraft.world.entity.Mob made(Land l, EntityType<?> k, int id) throws Exception {
    net.minecraft.world.entity.Mob m = (net.minecraft.world.entity.Mob) k.create(l);
    if (m == null) throw new Error("no " + k);
    m.setId(id);
    TrackingFamily.set(m, Entity.class, "random", RandomSource.create(id));
    TrackingFamily.set(m, net.minecraft.world.entity.Mob.class, "navigation", new Still(m, l));
    return m;
  }

  static void place(Land l, Entity e, double x, double y, double z, long[] at, int i) {
    e.setPosRaw(x, y, z);
    e.setBoundingBox(e.getDimensions(Pose.STANDING).makeBoundingBox(x, y, z));
    long now = MovementFamily.section(x, y, z);
    if (now == at[i]) return;
    if (at[i] != Long.MIN_VALUE) l.sections.getSection(at[i]).remove(e);
    l.sections.getOrCreateSection(at[i] = now).add(e);
  }

  static double ground(Land l, double x, double z) {
    BlockPos.MutableBlockPos p = new BlockPos.MutableBlockPos();
    int top = 200;
    while (top > -60 && l.world.getBlockState(p.set((int) Math.floor(x), top, (int) Math.floor(z))).isAir()) top--;
    return top + 1;
  }

  static final class Crowd {
    final net.minecraft.world.entity.Mob[] mobs = new net.minecraft.world.entity.Mob[MOBS];
    final GoalSelector[] targets = new GoalSelector[MOBS], goals = new GoalSelector[MOBS];
    final double[] x = new double[MOBS + PLAYERS], y = new double[MOBS + PLAYERS], z = new double[MOBS + PLAYERS];
    final long[] at = new long[MOBS + PLAYERS];
  }

  static Crowd last;

  static Crowd crowd(Land l) throws Exception {
    if (last != null) for (int i = 0; i < MOBS + PLAYERS; i++) l.sections.getSection(last.at[i]).remove(i < MOBS ? last.mobs[i] : l.about.get(i - MOBS)); // nobody is in two levels
    Crowd c = last = new Crowd();
    Arrays.fill(c.at, Long.MIN_VALUE);
    l.sections = new net.minecraft.world.level.entity.EntitySectionStorage<>(Entity.class, k -> net.minecraft.world.level.entity.Visibility.TICKING);
    l.getter = new net.minecraft.world.level.entity.LevelEntityGetterAdapter<>(new net.minecraft.world.level.entity.EntityLookup<>(), l.sections);
    Random r = new Random(5);
    double mid = LightingFamily.SIDE * 8;
    for (int i = 0; i < MOBS; i++) {
      c.mobs[i] = made(l, kinds[i % kinds.length], i + 1);
      c.targets[i] = (GoalSelector) TickFamily.get(c.mobs[i], net.minecraft.world.entity.Mob.class, "targetSelector");
      c.goals[i] = (GoalSelector) TickFamily.get(c.mobs[i], net.minecraft.world.entity.Mob.class, "goalSelector");
      c.x[i] = mid + Math.clamp(r.nextGaussian() * 25, -45, 45);
      c.z[i] = mid + Math.clamp(r.nextGaussian() * 25, -45, 45);
      c.y[i] = ground(l, c.x[i], c.z[i]);
      place(l, c.mobs[i], c.x[i], c.y[i], c.z[i], c.at, i);
      c.mobs[i].setOnGround(true);
    }
    for (int i = MOBS; i < MOBS + PLAYERS; i++) {
      c.x[i] = mid + Math.clamp(r.nextGaussian() * 25, -45, 45);
      c.z[i] = mid + Math.clamp(r.nextGaussian() * 25, -45, 45);
      c.y[i] = ground(l, c.x[i], c.z[i]);
      place(l, l.about.get(i - MOBS), c.x[i], c.y[i], c.z[i], c.at, i);
    }
    return c;
  }

  public static void main(String[] a) throws Throwable {
    java.io.PrintStream out = System.out;
    Land l = land(a);
    String only = System.getProperty("only", "");
    if (only.equals("odd")) System.err.println("odd cases: " + Long.toHexString(odd()));
    if (only.isEmpty() || only.equals("goals")) goals(l);
    if (only.isEmpty() || only.equals("sight")) sight(l);
    if (only.isEmpty() || only.equals("hunt")) hunt(l);
    if (only.isEmpty() || only.equals("jump")) jump(l);
    if (only.isEmpty() || only.equals("eggs")) eggs(l);
    System.setOut(out);
    System.exit(0);
  }

  /** NeoForge starts the game with a few of its constructors opened; a blow asks a class of NeoForge's that needs this one. */
  static void opened() throws Exception {
    byte[] b;
    try (java.io.InputStream in = GoalFamily.class.getResourceAsStream("/net/minecraft/world/level/storage/LevelResource.class")) { b = in.readAllBytes(); }
    java.io.DataInputStream d = new java.io.DataInputStream(new java.io.ByteArrayInputStream(b, 8, b.length - 8));
    int n = d.readUnsignedShort(), made = 0, takes = 0;
    for (int i = 1; i < n; i++) {
      int tag = d.readUnsignedByte();
      if (tag == 1) { String u = d.readUTF(); if (u.equals("<init>")) made = i; if (u.equals("(Ljava/lang/String;)V")) takes = i; }
      else if (tag == 5 || tag == 6) { d.skipBytes(8); i++; }
      else d.skipBytes(tag == 7 || tag == 8 || tag == 16 || tag == 19 || tag == 20 ? 2 : tag == 15 ? 3 : 4);
    }
    byte[] method = { 0, 2, (byte) (made >> 8), (byte) made, (byte) (takes >> 8), (byte) takes };
    int at = b.length - d.available();
    while (!Arrays.equals(b, at, at + 6, method, 0, 6)) at++;
    b[at + 1] = 1;
    MethodHandles.privateLookupIn(net.minecraft.world.level.storage.LevelData.class, MethodHandles.lookup()).defineClass(b);
  }

  static Land land(String[] a) throws Throwable {
    opened();
    Class.forName("net.neoforged.fml.loading.FMLEnvironment");
    java.lang.reflect.Field side = net.neoforged.fml.loading.FMLEnvironment.class.getDeclaredField("dist");
    TrackingFamily.U.putObject(TrackingFamily.U.staticFieldBase(side), TrackingFamily.U.staticFieldOffset(side), net.neoforged.api.distmarker.Dist.DEDICATED_SERVER);
    Land l = MovementFamily.land(Land.class, java.nio.file.Path.of(a[1]));
    kinds = new EntityType<?>[] { EntityType.ZOMBIE, EntityType.COW, EntityType.IRON_GOLEM, EntityType.SHEEP, EntityType.CAT, EntityType.CREEPER, EntityType.CHICKEN, EntityType.SKELETON, EntityType.RABBIT, EntityType.PIG, EntityType.SPIDER, EntityType.OCELOT, EntityType.VILLAGER, EntityType.FOX };
    l.at = new long[] { Long.MAX_VALUE, Long.MAX_VALUE, Long.MAX_VALUE, Long.MAX_VALUE };
    l.source = TrackingFamily.blank(Chunks.class);
    l.source.land = l;
    l.server = TrackingFamily.blank(net.minecraft.server.dedicated.DedicatedServer.class);
    TrackingFamily.set(l.server, net.minecraft.server.MinecraftServer.class, "levels", new LinkedHashMap<>(Map.of(Level.OVERWORLD, l)));
    l.rules = new GameRules();
    l.points = TrackingFamily.blank(BrainFamily.Points.class);
    l.registries = RegistryAccess.fromRegistryOfRegistries(net.minecraft.core.registries.BuiltInRegistries.REGISTRY);
    l.board = new net.minecraft.server.ServerScoreboard(l.server);
    TrackingFamily.set(l, Level.class, "random", RandomSource.create(1));
    TrackingFamily.set(l, ServerLevel.class, "pathTypesByPosCache", new net.minecraft.world.level.pathfinder.PathTypeCache());
    Harm harm = TrackingFamily.blank(Harm.class);
    harm.kind = new net.minecraft.world.damagesource.DamageType("mob", 0.1F);
    TrackingFamily.set(l, Level.class, "damageSources", harm);
    // NeoForge's own mod registers the kinds of fluid; no mod runs here
    SurroundingsFamily.kind(net.neoforged.neoforge.common.NeoForgeMod.EMPTY_TYPE, net.neoforged.neoforge.fluids.FluidType.Properties.create().motionScale(1).canPushEntity(false).pathType(null).adjacentPathType(null));
    SurroundingsFamily.kind(net.neoforged.neoforge.common.NeoForgeMod.WATER_TYPE, net.neoforged.neoforge.fluids.FluidType.Properties.create());
    SurroundingsFamily.kind(net.neoforged.neoforge.common.NeoForgeMod.LAVA_TYPE, net.neoforged.neoforge.fluids.FluidType.Properties.create().motionScale(0.0023333333333333335).pathType(net.minecraft.world.level.pathfinder.PathType.LAVA).adjacentPathType(null));
    for (java.lang.reflect.Field f : net.neoforged.neoforge.common.NeoForgeMod.class.getDeclaredFields()) // and its attributes
      if (f.getType() == Holder.class && f.getGenericType().getTypeName().contains("Attribute")) TrackingFamily.set(MovementFamily.open(f).get(null), net.neoforged.neoforge.registries.DeferredHolder.class, "holder", Holder.direct(new net.minecraft.world.entity.ai.attributes.RangedAttribute(f.getName(), 1, 0, 1024)));
    MovementFamily.Mob walker = MovementFamily.mob(MovementFamily.Mob.class, l, 1);
    MovementFamily.put(walker, new double[] { 0.6, 1.95 }, 40, 80, 40);
    MovementFamily.open(Entity.class.getDeclaredMethod("collide", Vec3.class)).invoke(walker, new Vec3(0.1, -0.1, 0.1)); // creatures walk before they choose: this loads all the movement code
    // a blow is noted and goes no further, as a mod can have it
    net.neoforged.neoforge.common.NeoForge.EVENT_BUS.addListener(net.neoforged.neoforge.event.entity.living.LivingIncomingDamageEvent.class, e -> { saw(e.getEntity().getId() * 31L + Float.floatToIntBits(e.getAmount())); e.setCanceled(true); });
    net.neoforged.neoforge.common.NeoForge.EVENT_BUS.addListener(net.neoforged.neoforge.event.entity.living.LivingChangeTargetEvent.class, e -> saw(e.getEntity().getId() * 37L));
    net.neoforged.neoforge.common.NeoForge.EVENT_BUS.addListener(net.neoforged.neoforge.event.entity.living.LivingEvent.LivingVisibilityEvent.class, e -> saw(e.getEntity().getId() * 41L));
    net.neoforged.neoforge.common.NeoForge.EVENT_BUS.start();
    l.about = new ArrayList<>();
    Item[] held = { Items.WHEAT, Items.STONE, Items.CARROT, Items.AIR, Items.WHEAT_SEEDS, Items.BONE };
    for (int i = 0; i < PLAYERS; i++) {
      Someone p = TrackingFamily.entity(Someone.class, EntityType.PLAYER, 5000 + i);
      TrackingFamily.set(p, Entity.class, "level", l);
      TrackingFamily.set(p, LivingEntity.class, "activeEffects", new HashMap<>());
      TrackingFamily.set(p, Entity.class, "dimensions", EntityDimensions.scalable(0.6F, 1.8F).withEyeHeight(1.62F));
      TrackingFamily.setInt(p, Entity.class, "eyeHeight", Float.floatToRawIntBits(1.62F));
      p.holds = new ItemStack(held[i % held.length]);
      p.watching = i == 3;
      p.building = i == 7;
      l.about.add(p);
    }
    return l;
  }

  static void goals(Land l) throws Throwable {
    Meter m = null;
    Set<String> digests = new HashSet<>();
    long started = 0, odd = odd();
    for (int lap = 0; lap < Integer.getInteger("laps", LAPS); lap++) {
      if (lap <= LAPS / 2) m = new Meter();
      Crowd c = crowd(l);
      l.marks = seen = 0;
      l.time = 1000;
      started = 0;
      Arrays.fill(l.at, Long.MAX_VALUE);
      TrackingFamily.set(l, Level.class, "random", RandomSource.create(1));
      Random r = new Random(9);
      for (int t = 0; t < TICKS; t++) {
        l.time++;
        for (int i = 0; i < MOBS + PLAYERS; i++) {
          Entity e = i < MOBS ? c.mobs[i] : l.about.get(i - MOBS);
          c.x[i] += (r.nextDouble() - 0.5) * 0.5;
          c.z[i] += (r.nextDouble() - 0.5) * 0.5;
          place(l, e, c.x[i], c.y[i], c.z[i], c.at, i);
          e.tickCount++;
          if (i < MOBS) c.mobs[i].setHealth(c.mobs[i].getMaxHealth());
        }
        for (int k = 0; k < 6; k++) { // someone is hit, or may not move for a while
          net.minecraft.world.entity.Mob e = c.mobs[r.nextInt(MOBS)], by = c.mobs[r.nextInt(MOBS)];
          if (e != by) e.setLastHurtByMob(by);
          c.goals[r.nextInt(MOBS)].setControlFlag(Goal.Flag.values()[r.nextInt(4)], r.nextInt(3) != 0);
        }
        meter(m, t);
        for (int i = 0; i < MOBS; i++) {
          c.mobs[i].getSensing().tick();
          if ((t + i) % 2 != 0) {
            c.targets[i].tickRunningGoals(false);
            c.goals[i].tickRunningGoals(false);
          } else {
            c.targets[i].tick();
            c.goals[i].tick();
          }
        }
        m.pause();
        for (int i = 0; i < MOBS; i++) {
          net.minecraft.world.entity.Mob e = c.mobs[i];
          saw(e.getTarget() == null ? 0 : e.getTarget().getId());
          for (GoalSelector s : new GoalSelector[] { c.targets[i], c.goals[i] }) for (WrappedGoal g : s.getAvailableGoals()) { saw(g.isRunning() ? g.getPriority() * 31L + g.getGoal().getClass().getSimpleName().hashCode() : 1); if (g.isRunning()) started++; }
          saw(e.getRandom().nextInt());
        }
      }
      m.stop0();
      digests.add(Long.toHexString(seen * 31 + l.marks + l.at[0] * 7 + l.at[3] + odd * 13));
    }
    System.err.println("goals: outcome " + Long.toHexString(seen) + ", chunks marked " + Long.toHexString(l.marks) + ", last four " + Arrays.toString(l.at));
    System.err.println("odd cases: " + Long.toHexString(odd));
    System.err.println("goals running, summed over ticks: " + started);
    if (started < MOBS) throw new Error("almost nothing ran");
    m.print("entity-tick.goals", MOBS * TICKS, digests.size() == 1 ? digests.iterator().next() : "CHANGED-BETWEEN-LAPS");
  }

  /** A goal that does what mods' goals may: comes and goes as chance has it, and now and then changes the very selector that is going through it. */
  static StringBuilder TRACE;
  static class Odd extends Goal {
    final GoalSelector in;
    final List<Goal> all;
    final Random r;
    final int id;
    int deep;
    Odd(GoalSelector in, List<Goal> all, Random r, int id) { this.in = in; this.all = all; this.r = r; this.id = id; setFlags(some()); }
    @Override public int hashCode() { return id * 0x9E3779B1; } // where the set keeps it, and so what a change under the loop does, is the same each time
    EnumSet<Flag> some() { EnumSet<Flag> s = EnumSet.noneOf(Flag.class); for (Flag f : Flag.values()) if (r.nextInt(3) == 0) s.add(f); return s; }
    void say(int what) { saw(id * 97L + what); if (TRACE != null) TRACE.append(id + ":" + what + " "); }
    void meddle(int one) {
      if (r.nextInt(one) != 0) return;
      int how = r.nextInt(8);
      say(50 + how);
      switch (how) {
        case 0 -> { Goal g = r.nextInt(3) == 0 ? new Own(in, all, r, all.size()) : new Odd(in, all, r, all.size()); all.add(g); in.addGoal(r.nextInt(6), g); }
        case 1 -> in.removeGoal(all.get(r.nextInt(all.size())));
        case 2 -> { Goal g = all.get(r.nextInt(all.size())); in.removeAllGoals(x -> x == g); }
        case 3 -> { if (all.get(r.nextInt(all.size())) instanceof Odd g) g.setFlags(some()); }
        case 4 -> { EnumSet<Flag> mine = getFlags(); if (!mine.remove(Flag.LOOK)) mine.add(Flag.LOOK); } // the live set, changed behind the goal's back
        case 5 -> in.setControlFlag(Flag.values()[r.nextInt(4)], r.nextInt(4) != 0);
        case 6 -> { if (deep++ == 0 && r.nextInt(3) == 0) { if (r.nextBoolean()) in.tick(); else in.tickRunningGoals(true); } deep--; }
        default -> { for (WrappedGoal g : in.getAvailableGoals()) if (r.nextInt(6) == 0) { if (g.isRunning()) g.stop(); else g.start(); } }
      }
    }
    @Override public boolean canUse() { say(1); meddle(40); return r.nextInt(3) == 0; }
    @Override public boolean canContinueToUse() { say(2); meddle(40); return r.nextInt(5) != 0; }
    @Override public boolean isInterruptable() { say(3); return r.nextInt(6) != 0; }
    @Override public boolean requiresUpdateEveryTick() { say(4); return id % 3 == 0; }
    @Override public void start() { say(5); meddle(30); }
    @Override public void stop() { say(6); meddle(30); }
    @Override public void tick() { say(7); meddle(30); }
  }

  /** One that says itself which flags it needs. */
  static final class Own extends Odd {
    Own(GoalSelector in, List<Goal> all, Random r, int id) { super(in, all, r, id); }
    @Override public EnumSet<Flag> getFlags() { say(8); return super.getFlags(); }
  }

  /** What selectors do in the odd cases no creature of the game's own has; every call each goal gets, in order. */
  static long odd() {
    long was = seen, said = 1;
    seen = 0;
    for (int n = 0; n < Integer.getInteger("cases", 2000); n++) {
      if (Integer.getInteger("trace", -1) == n) TRACE = new StringBuilder();
      Random r = new Random(n);
      GoalSelector s = new GoalSelector(() -> net.minecraft.util.profiling.InactiveProfiler.INSTANCE);
      List<Goal> all = new ArrayList<>();
      for (int i = 0; i < 9; i++) { all.add(n % 5 == 0 && i == 4 ? new Own(s, all, r, i) : new Odd(s, all, r, i)); s.addGoal(r.nextInt(6), all.get(i)); }
      for (int t = 0; t < 60; t++) {
        try { if (t % 2 == 0) s.tick(); else s.tickRunningGoals(false); } catch (RuntimeException e) { saw(e.getClass().getName().hashCode()); if (TRACE != null) TRACE.append(e); }
        if (TRACE != null) TRACE.append("\n" + t + " ");
        for (WrappedGoal g : s.getAvailableGoals()) saw(g.isRunning() ? g.getPriority() : 9);
        saw(r.nextInt());
      }
      if (TRACE != null) { System.err.println(TRACE); TRACE = null; }
      if (Integer.getInteger("trace", -1) == -2) System.err.println(n + " " + Long.toHexString(seen));
      said = said * 31 + seen;
      seen = 0;
    }
    seen = was;
    return said;
  }

  static void meter(Meter m, int t) { m.start0(t == 0); }

  static void sight(Land l) throws Throwable {
    Crowd c = crowd(l);
    // the saved land is open: trees, fences, windows and huts between them
    BlockState[] placed = { Blocks.STONE.defaultBlockState(), Blocks.OAK_LEAVES.defaultBlockState(), Blocks.GLASS.defaultBlockState(), Blocks.OAK_FENCE.defaultBlockState(), Blocks.OAK_SLAB.defaultBlockState(), Blocks.SHORT_GRASS.defaultBlockState(), Blocks.WATER.defaultBlockState(), Blocks.OAK_PLANKS.defaultBlockState(), Blocks.CHEST.defaultBlockState(), Blocks.DIRT.defaultBlockState() };
    Random q = new Random(8);
    for (int i = 0; i < 500; i++) {
      int x = LightingFamily.SIDE * 8 + q.nextInt(90) - 45, z = LightingFamily.SIDE * 8 + q.nextInt(90) - 45, y = (int) ground(l, x, z);
      BlockState s = placed[q.nextInt(placed.length)];
      for (int up = 0; up < 3; up++) for (int w = 0; w < 1 + i % 4; w++) if (y + up < 319) l.world.at(x + w >> 4, z >> 4).getSection((y + up >> 4) + 4).setBlockState(x + w & 15, y + up & 15, z & 15, s);
    }
    Meter m = null;
    Set<String> digests = new HashSet<>();
    long[] found = new long[2];
    int asks = 60000;
    for (int lap = 0; lap < 20; lap++) {
      if (lap <= 10) m = new Meter();
      Arrays.fill(found, 0);
      Arrays.fill(l.at, Long.MAX_VALUE);
      l.marks = seen = 0;
      Random r = new Random(3);
      int[] who = new int[asks], whom = new int[asks];
      for (int i = 0; i < asks; i++) { // most are asked about someone near
        who[i] = r.nextInt(MOBS);
        do whom[i] = r.nextInt(MOBS); while (r.nextInt(8) != 0 && c.mobs[who[i]].distanceToSqr(c.mobs[whom[i]]) > 400);
      }
      m.start();
      for (int i = 0; i < asks; i++) {
        boolean sees = c.mobs[who[i]].hasLineOfSight(c.mobs[whom[i]]);
        found[sees ? 1 : 0]++;
        seen = seen * 31 + (sees ? 1 : 2);
      }
      m.stop();
      digests.add(Long.toHexString(seen * 31 + l.marks * 7 + l.at[0] + l.at[1] * 3 + l.at[3]));
    }
    System.err.println("sight: hidden, seen " + Arrays.toString(found));
    if (found[0] == 0 || found[1] == 0) throw new Error("one answer only");
    System.err.println("sight: answers " + Long.toHexString(seen) + ", chunks marked " + Long.toHexString(l.marks) + ", last four " + Arrays.toString(l.at));
    m.print("entity-tick.line-of-sight", asks, digests.size() == 1 ? digests.iterator().next() : "CHANGED-BETWEEN-LAPS");
  }

  /** The golems' search for monsters among everything that lives about them, on its own. */
  static void hunt(Land l) throws Throwable {
    Crowd c = crowd(l);
    MethodHandle find = MethodHandles.lookup().unreflect(MovementFamily.open(net.minecraft.world.entity.ai.goal.target.NearestAttackableTargetGoal.class.getDeclaredMethod("findTarget")));
    java.lang.reflect.Field target = MovementFamily.open(net.minecraft.world.entity.ai.goal.target.NearestAttackableTargetGoal.class.getDeclaredField("target")), type = MovementFamily.open(net.minecraft.world.entity.ai.goal.target.NearestAttackableTargetGoal.class.getDeclaredField("targetType"));
    List<net.minecraft.world.entity.ai.goal.target.NearestAttackableTargetGoal<?>> hunts = new ArrayList<>();
    for (int i = 0; i < MOBS; i++) if (c.mobs[i].getType() == EntityType.IRON_GOLEM) for (WrappedGoal g : c.targets[i].getAvailableGoals())
      if (g.getGoal() instanceof net.minecraft.world.entity.ai.goal.target.NearestAttackableTargetGoal<?> n && type.get(n) == net.minecraft.world.entity.Mob.class) hunts.add(n);
    Meter m = null;
    Set<String> digests = new HashSet<>();
    int times = 400, found = 0;
    for (int lap = 0; lap < 20; lap++) {
      if (lap <= 10) m = new Meter();
      Arrays.fill(l.at, Long.MAX_VALUE);
      l.marks = seen = found = 0;
      m.start();
      for (int t = 0; t < times; t++) for (net.minecraft.world.entity.ai.goal.target.NearestAttackableTargetGoal<?> n : hunts) {
        find.invoke(n);
        Entity e = (Entity) target.get(n);
        if (e != null) found++;
        saw(e == null ? 0 : e.getId());
      }
      m.stop();
      for (net.minecraft.world.entity.Mob e : c.mobs) e.getSensing().tick();
      digests.add(Long.toHexString(seen * 31 + l.marks + l.at[0]));
    }
    System.err.println(hunts.size() + " golems hunt, found " + found + " of " + hunts.size() * times);
    if (found == 0) throw new Error("nobody was found");
    m.print("entity-tick.target-search", hunts.size() * times, digests.size() == 1 ? digests.iterator().next() : "CHANGED-BETWEEN-LAPS");
  }

  static void jump(Land l) throws Throwable {
    MethodHandles.Lookup in = MethodHandles.privateLookupIn(LongJumpToRandomPos.class, MethodHandles.lookup());
    MethodHandle start = in.unreflect(MovementFamily.open(LongJumpToRandomPos.class.getDeclaredMethod("start", ServerLevel.class, net.minecraft.world.entity.Mob.class, long.class))),
      tick = in.unreflect(MovementFamily.open(LongJumpToRandomPos.class.getDeclaredMethod("tick", ServerLevel.class, net.minecraft.world.entity.Mob.class, long.class)));
    java.lang.reflect.Field chosen = MovementFamily.open(LongJumpToRandomPos.class.getDeclaredField("chosenJump")), left = MovementFamily.open(LongJumpToRandomPos.class.getDeclaredField("jumpCandidates"));
    int goats = 40, times = 6;
    Meter m = null;
    Set<String> digests = new HashSet<>();
    long jumps = 0, looked = 0;
    for (int lap = 0; lap < 12; lap++) {
      if (lap <= 6) m = new Meter();
      l.marks = seen = jumps = looked = 0;
      Arrays.fill(l.at, Long.MAX_VALUE);
      TrackingFamily.set(l, Level.class, "random", RandomSource.create(1));
      Random r = new Random(4);
      net.minecraft.world.entity.Mob[] herd = new net.minecraft.world.entity.Mob[goats];
      List<LongJumpToRandomPos<net.minecraft.world.entity.Mob>> how = new ArrayList<>();
      for (int i = 0; i < goats; i++) {
        herd[i] = made(l, EntityType.GOAT, i + 1);
        double x = 60 + r.nextInt(LightingFamily.SIDE * 16 - 120) + 0.5, z = 60 + r.nextInt(LightingFamily.SIDE * 16 - 120) + 0.5, y = ground(l, x, z);
        herd[i].setPosRaw(x, y, z);
        herd[i].setOnGround(true);
        // as a goat has it; every other one as a frog, which looks for its leaves first
        how.add(i % 2 == 0 ? new LongJumpToRandomPos<>(net.minecraft.util.valueproviders.UniformInt.of(600, 1200), 5, 5, 3.5714288F, g -> net.minecraft.sounds.SoundEvents.GOAT_LONG_JUMP)
          : new LongJumpToPreferredBlock<>(net.minecraft.util.valueproviders.UniformInt.of(100, 140), 2, 4, 3.5714288F, g -> net.minecraft.sounds.SoundEvents.FROG_LONG_JUMP, net.minecraft.tags.BlockTags.FROG_PREFER_JUMP_TO, 0.5F, (g, p) -> !l.getBlockState(p.below()).isAir() && l.getBlockState(p).isAir()));
      }
      m.start();
      for (int i = 0; i < goats; i++) {
        start.invoke(how.get(i), (ServerLevel) l, herd[i], 0L);
        for (int t = 0; t < times && chosen.get(how.get(i)) == null; t++) tick.invoke(how.get(i), (ServerLevel) l, herd[i], (long) t);
      }
      m.stop();
      for (int i = 0; i < goats; i++) {
        List<?> rest = (List<?>) left.get(how.get(i));
        Vec3 got = (Vec3) chosen.get(how.get(i));
        if (got != null) jumps++;
        looked += rest.size();
        saw(rest.size());
        saw(got == null ? 0 : 1); // which angle is tried first is drawn from the clock
        for (Object o : rest) saw(((LongJumpToRandomPos.PossibleJump) o).getJumpTarget().asLong());
      }
      saw(l.getRandom().nextInt());
      digests.add(Long.toHexString(seen * 31 + l.marks));
    }
    System.err.println("jumps chosen " + jumps + ", places left " + looked);
    if (jumps == 0) throw new Error("nobody jumped");
    m.print("entity-tick.long-jump", goats, digests.size() == 1 ? digests.iterator().next() : "CHANGED-BETWEEN-LAPS");
  }

  static void eggs(Land l) throws Throwable {
    int herd = 60;
    Random r = new Random(6);
    PathfinderMob[] mobs = new PathfinderMob[herd];
    long[] at = new long[herd];
    Arrays.fill(at, Long.MIN_VALUE);
    for (int i = 0; i < herd; i++) {
      mobs[i] = (PathfinderMob) made(l, EntityType.ZOMBIE, i + 1);
      double x = 40 + r.nextInt(LightingFamily.SIDE * 16 - 80) + 0.5, z = 40 + r.nextInt(LightingFamily.SIDE * 16 - 80) + 0.5, y = ground(l, x, z);
      if (i % 7 == 0) y = i % 2 == 0 ? 319 : -62;
      place(l, mobs[i], x, y, z, at, i);
      if (i % 5 == 0) { // some find one
        BlockPos p = mobs[i].blockPosition().offset(r.nextInt(30) - 15, 1, r.nextInt(30) - 15);
        ChunkAccess k = l.world.at(p.getX() >> 4, p.getZ() >> 4);
        if (k != null && p.getY() < 318) for (int up = 0; up < 3; up++) k.getSection(k.getSectionIndex(p.getY() + up)).setBlockState(p.getX() & 15, p.getY() + up & 15, p.getZ() & 15, up == 0 && i % 10 == 0 ? Blocks.TURTLE_EGG.defaultBlockState() : Blocks.AIR.defaultBlockState());
      }
    }
    Meter m = null;
    Set<String> digests = new HashSet<>();
    long found = 0;
    for (int lap = 0; lap < 16; lap++) {
      if (lap <= 8) m = new Meter();
      l.marks = seen = found = 0;
      Arrays.fill(l.at, Long.MAX_VALUE);
      RemoveBlockGoal[] goals = new RemoveBlockGoal[herd];
      for (int i = 0; i < herd; i++) { goals[i] = new RemoveBlockGoal(Blocks.TURTLE_EGG, mobs[i], 1.0, 3); TrackingFamily.set(mobs[i], Entity.class, "random", RandomSource.create(i)); }
      m.start();
      for (int i = 0; i < herd; i++) {
        boolean got = goals[i].canUse();
        if (got) found++;
        saw(got ? 1 : 2);
      }
      m.stop();
      for (int i = 0; i < herd; i++) saw(mobs[i].getRandom().nextInt());
      java.lang.reflect.Field where = MovementFamily.open(MoveToBlockGoal.class.getDeclaredField("blockPos"));
      for (int i = 0; i < herd; i++) saw(((BlockPos) where.get(goals[i])).asLong());
      digests.add(Long.toHexString(seen * 31 + l.marks + l.at[0] * 7 + l.at[1] * 5 + l.at[2] * 3 + l.at[3]));
    }
    System.err.println("eggs found " + found + " of " + herd);
    if (found == 0 || found == herd) throw new Error("one answer only");
    m.print("entity-tick.block-search", herd, digests.size() == 1 ? digests.iterator().next() : "CHANGED-BETWEEN-LAPS");
  }
}
