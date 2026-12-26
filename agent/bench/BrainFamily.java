// The game's own Brain.tick for villagers of every trade, with the game's own behaviours (VillagerGoalPackages) and activities: memories come, run out and are taken away, activities
// change, behaviours start, run and stop. The land has no points of interest and no raid; sensors are left out (they only write memories, which the bench does itself).
// See "Adding a family" in agent/README.md.
import com.google.common.collect.*;
import com.mojang.datafixers.util.Pair;
import java.util.*;
import net.minecraft.core.*;
import net.minecraft.server.level.*;
import net.minecraft.util.RandomSource;
import net.minecraft.world.entity.*;
import net.minecraft.world.entity.ai.Brain;
import net.minecraft.world.entity.ai.behavior.*;
import net.minecraft.world.entity.ai.memory.*;
import net.minecraft.world.entity.ai.village.poi.*;
import net.minecraft.world.entity.npc.*;
import net.minecraft.world.entity.schedule.Activity;
import net.minecraft.world.level.*;

public class BrainFamily {
  static final int VILLAGERS = 400, TICKS = 40, LAPS = 14;

  static class Points extends PoiManager {
    Points() { super(null, null, null, false, null, null, null); } // never run: allocated without it
    @Override public java.util.stream.Stream<PoiRecord> getInRange(java.util.function.Predicate<Holder<PoiType>> t, BlockPos p, int r, Occupancy o) { return java.util.stream.Stream.empty(); }
    @Override public java.util.stream.Stream<PoiRecord> getInSquare(java.util.function.Predicate<Holder<PoiType>> t, BlockPos p, int r, Occupancy o) { return java.util.stream.Stream.empty(); }
    @Override public Optional<BlockPos> take(java.util.function.Predicate<Holder<PoiType>> t, java.util.function.BiPredicate<Holder<PoiType>, BlockPos> p, BlockPos at, int r) { return Optional.empty(); }
    @Override public boolean existsAtPosition(net.minecraft.resources.ResourceKey<PoiType> k, BlockPos p) { return true; }
    @Override public boolean exists(BlockPos p, java.util.function.Predicate<Holder<PoiType>> t) { return true; }
    @Override public boolean release(BlockPos p) { return true; }
    @Override public int sectionsToVillage(SectionPos p) { return 7; }
  }

  static class Land extends PathFamily.Land {
    long time = 1000;
    Points points;
    net.minecraft.server.MinecraftServer server;
    @Override public net.minecraft.server.MinecraftServer getServer() { return server; }
    @Override public long getGameTime() { return time; }
    @Override public long getDayTime() { return time; }
    @Override public PoiManager getPoiManager() { return points; }
    @Override public net.minecraft.world.entity.raid.Raid getRaidAt(BlockPos p) { return null; }
    @Override public boolean isVillage(BlockPos p) { return true; }
    @Override public boolean isVillage(SectionPos p) { return true; }
    @Override public void broadcastEntityEvent(Entity e, byte b) { saw(b); }
    @Override public GameRules getGameRules() { return rules; }
    @Override public void playSound(net.minecraft.world.entity.player.Player p, double x, double y, double z, net.minecraft.sounds.SoundEvent s, net.minecraft.sounds.SoundSource c, float v, float w) { saw(13); }
    @Override public void playSound(net.minecraft.world.entity.player.Player p, BlockPos at, net.minecraft.sounds.SoundEvent s, net.minecraft.sounds.SoundSource c, float v, float w) { saw(13); }
    GameRules rules;
    @Override public boolean canSeeSky(BlockPos p) { return p.getY() > 68; }
    @Override public boolean isRaining() { return false; }
  }

  static class Folk extends Villager {
    VillagerData data;
    Folk() { super(null, null); }
    @Override public VillagerData getVillagerData() { return data; }
    @Override public boolean isBaby() { return false; }
    @Override public boolean isSleeping() { return false; }
    @Override public boolean isInWater() { return false; }
    @Override public boolean isInLava() { return false; }
    @Override public boolean isTrading() { return false; }
    @Override public void setVillagerData(VillagerData d) { data = d; saw(d.getProfession().name().hashCode()); }
    /** The game's own: the creature gets another brain while the old one still walks its behaviours. */
    @Override public void refreshBrain(ServerLevel l) {
      super.refreshBrain(l);
      try { seedAll(getBrain(), getId() * 17); } catch (Exception e) { throw new IllegalStateException(e); }
    }
    @Override public void releasePoi(MemoryModuleType<GlobalPos> t) { saw(11); }
    @Override public float getHealth() { return 20; }
    @Override public Pose getPose() { return Pose.STANDING; }
    @Override public void setPose(Pose p) { saw(p.ordinal()); }
    @Override public net.minecraft.world.item.ItemStack getItemBySlot(EquipmentSlot s) { return net.minecraft.world.item.ItemStack.EMPTY; }
    @Override public void setItemSlot(EquipmentSlot s, net.minecraft.world.item.ItemStack i) { }
    @Override public int getPlayerReputation(net.minecraft.world.entity.player.Player p) { return 0; }
    @Override public int getUnhappyCounter() { return 0; }
  }

  /** Where to go is asked of it, and noted; the walk itself is PathFamily's. */
  static class Still extends net.minecraft.world.entity.ai.navigation.GroundPathNavigation {
    Still(Mob m, Level l) { super(m, l); }
    @Override public net.minecraft.world.level.pathfinder.Path createPath(BlockPos p, int near) { saw(p.asLong() + near); return null; }
    @Override public net.minecraft.world.level.pathfinder.Path createPath(Entity e, int near) { saw(e.getId()); return null; }
    @Override public boolean moveTo(net.minecraft.world.level.pathfinder.Path p, double speed) { return false; }
  }

  static long seen;
  static void saw(long v) { seen = seen * 0x100000001b3L ^ v; }

  /** Every list a brain shuffles draws from its own seed, not the clock. */
  static void seed(BehaviorControl<?> b, int s) throws Exception {
    if (!(b instanceof GateBehavior)) return;
    ShufflingList<?> l = (ShufflingList<?>) TickFamily.get(b, GateBehavior.class, "behaviors");
    TrackingFamily.set(l, ShufflingList.class, "random", RandomSource.create(s));
    for (ShufflingList.WeightedEntry<?> x : (List<ShufflingList.WeightedEntry<?>>) TickFamily.get(l, ShufflingList.class, "entries")) seed((BehaviorControl<?>) x.getData(), s + 1);
  }

  @SuppressWarnings("unchecked")
  static void seedAll(Brain<?> b, int s) throws Exception {
    for (Map<Activity, Set<BehaviorControl<?>>> m : ((Map<Integer, Map<Activity, Set<BehaviorControl<?>>>>) TickFamily.get(b, Brain.class, "availableBehaviorsByPriority")).values()) for (Set<BehaviorControl<?>> all : m.values()) for (BehaviorControl<?> k : all) seed(k, s);
  }

  @SuppressWarnings("unchecked")
  public static void main(String[] a) throws Throwable {
    Land l = MovementFamily.land(Land.class, java.nio.file.Path.of(a[1]));
    l.source = TrackingFamily.blank(PathFamily.Chunks.class);
    l.source.land = l;
    l.server = TrackingFamily.blank(net.minecraft.server.dedicated.DedicatedServer.class);
    TrackingFamily.set(l.server, net.minecraft.server.MinecraftServer.class, "levels", new LinkedHashMap<>(Map.of(Level.OVERWORLD, l)));
    l.rules = new GameRules();
    l.points = TrackingFamily.blank(Points.class);
    TrackingFamily.set(l, Level.class, "random", RandomSource.create(1));
    TrackingFamily.set(l, ServerLevel.class, "pathTypesByPosCache", new net.minecraft.world.level.pathfinder.PathTypeCache());
    List<MemoryModuleType<?>> memories = (List<MemoryModuleType<?>>) TickFamily.get(null, Villager.class, "MEMORY_TYPES");
    List<VillagerProfession> trades = new ArrayList<>();
    for (var t : net.minecraft.core.registries.BuiltInRegistries.VILLAGER_PROFESSION) trades.add(t);
    // what a villager can hold without a neighbour, a door or a bed being there
    MemoryModuleType<?>[] script = { MemoryModuleType.HOME, MemoryModuleType.JOB_SITE, MemoryModuleType.MEETING_POINT, MemoryModuleType.HEARD_BELL_TIME, MemoryModuleType.LAST_SLEPT, MemoryModuleType.LAST_WOKEN, MemoryModuleType.LAST_WORKED_AT_POI, MemoryModuleType.GOLEM_DETECTED_RECENTLY, MemoryModuleType.CANT_REACH_WALK_TARGET_SINCE, MemoryModuleType.HIDING_PLACE };
    Folk[] folk = new Folk[VILLAGERS];
    Random r = new Random(5);
    for (int i = 0; i < VILLAGERS; i++) {
      Folk v = folk[i] = TrackingFamily.entity(Folk.class, EntityType.VILLAGER, i + 1);
      TrackingFamily.set(v, Entity.class, "level", l);
      TrackingFamily.set(v, Entity.class, "random", RandomSource.create(i));
      TrackingFamily.set(v, Entity.class, "forgeFluidTypeHeight", new it.unimi.dsi.fastutil.objects.Object2DoubleArrayMap<>());
      TrackingFamily.set(v, Entity.class, "fluidHeight", new it.unimi.dsi.fastutil.objects.Object2DoubleArrayMap<>());
      TrackingFamily.set(v, LivingEntity.class, "attributes", new net.minecraft.world.entity.ai.attributes.AttributeMap(net.minecraft.world.entity.ai.attributes.AttributeSupplier.builder().add(net.minecraft.world.entity.ai.attributes.Attributes.MOVEMENT_SPEED, 0.5).add(net.minecraft.world.entity.ai.attributes.Attributes.FOLLOW_RANGE, 48).add(net.minecraft.world.entity.ai.attributes.Attributes.MAX_HEALTH, 20).add(net.minecraft.world.entity.ai.attributes.Attributes.STEP_HEIGHT, 0.6).build()));
      TrackingFamily.set(v, LivingEntity.class, "activeEffects", new HashMap<>());
      TrackingFamily.set(v, Mob.class, "lookControl", new net.minecraft.world.entity.ai.control.LookControl(v));
      TrackingFamily.set(v, Mob.class, "moveControl", new net.minecraft.world.entity.ai.control.MoveControl(v));
      TrackingFamily.set(v, Mob.class, "jumpControl", new net.minecraft.world.entity.ai.control.JumpControl(v));
      TrackingFamily.set(v, AbstractVillager.class, "inventory", new net.minecraft.world.SimpleContainer(8));
      TrackingFamily.set(v, Mob.class, "restrictCenter", BlockPos.ZERO);
      TrackingFamily.setInt(v, Mob.class, "restrictRadius", Float.floatToRawIntBits(-1f));
      TrackingFamily.set(v, Mob.class, "pathfindingMalus", new EnumMap<>(net.minecraft.world.level.pathfinder.PathType.class));
      TrackingFamily.set(v, Mob.class, "navigation", new Still(v, l));
      TickFamily.at(v, 20 + r.nextInt(80), 70, 20 + r.nextInt(80));
    }
    Meter meter = new Meter();
    Activity[] turns = { Activity.IDLE, Activity.WORK, Activity.MEET, Activity.REST, Activity.PANIC };
    String digest = "";
    for (int lap = 0; lap < Integer.getInteger("laps", LAPS); lap++) {
      seen = 0;
      r = new Random(9);
      TrackingFamily.set(l, Level.class, "random", RandomSource.create(1));
      l.time = 1000;
      for (Folk v : folk) {
        v.data = new VillagerData(VillagerType.PLAINS, trades.get(v.getId() % trades.size()), 1);
        TrackingFamily.set(v, Entity.class, "random", RandomSource.create(v.getId()));
        Brain<Villager> b = new Brain<>(memories, List.of(), ImmutableList.of(), () -> null);
        TrackingFamily.set(v, LivingEntity.class, "brain", b);
        TickFamily.call(v, Villager.class, "registerBrainGoals", new Class<?>[] { Brain.class }, b);
        seedAll(b, v.getId() * 31);
      }
      for (int t = 0; t < TICKS; t++) {
        l.time++;
        for (Folk v : folk) if (r.nextInt(6) == 0) {
          Brain<Villager> b = v.getBrain();
          MemoryModuleType k = script[r.nextInt(script.length)];
          Object value = k == MemoryModuleType.HOME || k == MemoryModuleType.JOB_SITE || k == MemoryModuleType.MEETING_POINT || k == MemoryModuleType.HIDING_PLACE ? GlobalPos.of(Level.OVERWORLD, v.blockPosition().offset(r.nextInt(9) - 4, 0, r.nextInt(9) - 4)) : k == MemoryModuleType.GOLEM_DETECTED_RECENTLY ? (Object) true : (Object) l.time;
          int how = r.nextInt(3);
          if (how == 0) b.eraseMemory(k); else if (how == 1) b.setMemory(k, value); else b.setMemoryWithExpiry(k, value, 1 + r.nextInt(12));
          if (r.nextInt(8) == 0) b.setActiveActivityIfPossible(turns[r.nextInt(turns.length)]);
        }
        meter.start0(t == 0);
        for (Folk v : folk) v.getBrain().tick(l, v);
        meter.pause();
        for (Folk v : folk) {
          Brain<Villager> b = v.getBrain();
          for (MemoryModuleType<?> m : memories) saw(b.hasMemoryValue(m) ? b.getTimeUntilExpiry(m) : -1);
          for (BehaviorControl<?> k : b.getRunningBehaviors()) saw(k.getClass().getSimpleName().hashCode());
          saw(b.getActiveNonCoreActivity().map(x -> x.getName().hashCode()).orElse(0));
          saw(v.getRandom().nextInt());
        }
      }
      meter.stop0();
      saw(l.getRandom().nextInt());
      String d = Long.toHexString(seen);
      if (!digest.isEmpty() && !digest.equals(d)) d = "laps-differ-" + d;
      digest = d;
    }
    meter.print("entity-tick.brain", TICKS * VILLAGERS, digest);
    System.exit(0);
  }
}
