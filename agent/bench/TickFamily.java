// The game's own ServerChunkCache.tickChunks over real chunks of a saved region with 20 players about: which chunks tick, where creatures try to spawn, which blocks are picked and tick,
// with players walking, blocks changing, chunks coming and going, spectators and a thunderstorm. See "Adding a family" in agent/README.md.
import java.lang.reflect.*;
import java.nio.file.Path;
import java.util.*;
import java.util.concurrent.CompletableFuture;
import it.unimi.dsi.fastutil.longs.*;
import net.minecraft.core.*;
import net.minecraft.server.level.*;
import net.minecraft.util.RandomSource;
import net.minecraft.world.TickRateManager;
import net.minecraft.world.entity.*;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.level.*;
import net.minecraft.world.level.biome.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.level.entity.*;
import net.minecraft.world.level.levelgen.*;
import net.minecraft.world.level.storage.*;

public class TickFamily {
  static final int PLAYERS = 20, BEASTS = 60, TICKS = 60, LAPS = 14, TILE = LightingFamily.SIDE, SIDE = TILE * 3; // the saved region side by side with itself: a server ticks far more chunks than fit in a cache

  /** With the game's own holders of chunks instead of ones that only note they were asked: IdleFamily. */
  static boolean holders;
  /** Everything that happened, in order. */
  static long seen;
  static final long[] found = new long[6];
  static void saw(long v) { seen = seen * 0x100000001b3L ^ v; }

  static class Land extends MovementFamily.Land {
    PathFamily.Chunks source;
    LevelChunk[] wide;
    @Override public BlockGetter getChunkForCollisions(int x, int z) { return x < 0 || z < 0 || x >= SIDE || z >= SIDE ? null : wide[z * SIDE + x]; }
    TickRateManager rate;
    GameRules rules;
    WritableLevelData data;
    List<Entity> beasts;
    long time;
    boolean storm;
    List<Object[]> undo;
    @Override public ServerChunkCache getChunkSource() { return source; }
    @Override public TickRateManager tickRateManager() { return rate; }
    @Override public GameRules getGameRules() { return rules; }
    @Override public LevelData getLevelData() { return data; }
    @Override public long getGameTime() { return time; }
    @Override public boolean isRaining() { return storm; }
    @Override public boolean isThundering() { return storm; }
    @Override protected BlockPos findLightningTargetAround(BlockPos p) { saw(p.asLong() * 13); return p; }
    @Override public boolean isRainingAt(BlockPos p) { return false; } // the bolt is not made
    @Override public Iterable<Entity> getAllEntities() { return beasts; }
    @Override public StructureManager structureManager() { return null; }
    @Override public BlockState getBlockState(BlockPos p) { LevelChunk c = (LevelChunk) getChunkForCollisions(p.getX() >> 4, p.getZ() >> 4); return c == null ? Blocks.AIR.defaultBlockState() : c.getBlockState(p); }
    @Override public Player getNearestPlayer(double x, double y, double z, double far, boolean spectators) { found[0]++; saw(Double.doubleToLongBits(x) * 31 + Double.doubleToLongBits(z)); return null; } // none: a spawn attempt ends here, its draws made
    @Override public void tickPrecipitation(BlockPos p) { found[1]++; saw(p.asLong()); int y = getChunk(p.getX() >> 4, p.getZ() >> 4).getHeight(Heightmap.Types.WORLD_SURFACE, p.getX(), p.getZ()) + 1; if ((p.getX() & 3) == 0) put(new BlockPos(p.getX(), y, p.getZ()), Blocks.SNOW.defaultBlockState()); }
    @Override public LevelChunk getChunk(int x, int z) { return (LevelChunk) getChunkForCollisions(x, z); }
    @Override public boolean hasChunk(int x, int z) { return getChunkForCollisions(x, z) != null; }
    @Override public boolean hasChunkAt(BlockPos p) { return hasChunk(p.getX() >> 4, p.getZ() >> 4); }
    @Override public int getMaxLocalRawBrightness(BlockPos p) { return p.getY() > 60 ? 10 : 2; }
    @Override public int getRawBrightness(BlockPos p, int less) { return p.getY() > 60 ? 10 : 2; }
    @Override public int getBrightness(LightLayer l, BlockPos p) { return p.getY() > 60 ? 10 : 2; }
    public boolean isAreaLoaded(BlockPos p, int by) { return hasChunk(p.getX() - by >> 4, p.getZ() - by >> 4) && hasChunk(p.getX() + by >> 4, p.getZ() + by >> 4); } // NeoForge's
    @Override public boolean setBlock(BlockPos p, BlockState s, int flags, int deep) { found[2]++; saw(p.asLong() * 31 + Block.getId(s)); put(p, s); return true; }
    @Override public boolean removeBlock(BlockPos p, boolean moving) { return setBlock(p, Blocks.AIR.defaultBlockState(), 3, 512); }
    @Override public boolean destroyBlock(BlockPos p, boolean drop, Entity by, int deep) { return setBlock(p, Blocks.AIR.defaultBlockState(), 3, 512); }
    @Override public void scheduleTick(BlockPos p, Block b, int in) { saw(p.asLong() * 7 + in); }
    void put(BlockPos p, BlockState s) {
      LevelChunk c = (LevelChunk) getChunkForCollisions(p.getX() >> 4, p.getZ() >> 4);
      if (c == null || p.getY() < getMinBuildHeight() || p.getY() >= getMaxBuildHeight()) return;
      BlockState was = c.getSection(c.getSectionIndex(p.getY())).setBlockState(p.getX() & 15, p.getY() & 15, p.getZ() & 15, s);
      c.getOrCreateHeightmapUnprimed(Heightmap.Types.WORLD_SURFACE).update(p.getX() & 15, p.getY(), p.getZ() & 15, s);
      undo.add(new Object[] { p, was });
      if (holders) HOLD[(p.getZ() >> 4) * SIDE + (p.getX() >> 4)].blockChanged(p);
    }
  }

  static final ChunkHolder[] HOLD = new ChunkHolder[SIDE * SIDE];

  /** A real holder; who its players are is asked only when there is something to tell them, and that is noted. */
  static ChunkHolder real(LevelChunk c, net.minecraft.world.level.lighting.LevelLightEngine light) throws Exception {
    ChunkHolder h = TrackingFamily.blank(ChunkHolder.class);
    TrackingFamily.set(h, GenerationChunkHolder.class, "pos", c.getPos());
    TrackingFamily.set(h, GenerationChunkHolder.class, "highestAllowedStatus", net.minecraft.world.level.chunk.status.ChunkStatus.FULL);
    var futures = new java.util.concurrent.atomic.AtomicReferenceArray<Object>(16);
    for (int i = 0; i < 12; i++) futures.set(i, CompletableFuture.completedFuture(ChunkResult.of(c)));
    TrackingFamily.set(h, GenerationChunkHolder.class, "futures", futures);
    TrackingFamily.set(h, ChunkHolder.class, "levelHeightAccessor", LightingFamily.HEIGHTS);
    TrackingFamily.set(h, ChunkHolder.class, "changedBlocksPerSection", new it.unimi.dsi.fastutil.shorts.ShortSet[LightingFamily.HEIGHTS.getSectionsCount()]);
    TrackingFamily.set(h, ChunkHolder.class, "skyChangedLightSectionFilter", new BitSet());
    TrackingFamily.set(h, ChunkHolder.class, "blockChangedLightSectionFilter", new BitSet());
    TrackingFamily.set(h, ChunkHolder.class, "lightEngine", light);
    TrackingFamily.set(h, ChunkHolder.class, "playerProvider", (ChunkHolder.PlayerProvider) (p, edge) -> { found[3]++; saw(p.toLong() * 2 + (edge ? 1 : 0)); return List.of(); });
    return h;
  }

  static class Holder1 extends ChunkHolder {
    Holder1() { super(null, 0, null, null, null, null); } // never run: allocated without it
    @Override public void broadcastChanges(LevelChunk c) { found[3]++; saw(c.getPos().toLong()); }
  }

  static class Walker extends ServerPlayer {
    boolean ghost;
    Walker() { super(null, null, null, null); }
    @Override public boolean isSpectator() { return ghost; }
  }

  static class Beast extends Mob {
    Beast() { super(null, null); }
    @Override public boolean isPersistenceRequired() { return getId() % 7 == 0; }
    @Override public boolean requiresCustomPersistence() { return false; }
    public MobCategory getClassification(boolean count) { return getId() % 3 == 0 ? MobCategory.CREATURE : MobCategory.MONSTER; }
    @Override public Iterable<net.minecraft.world.item.ItemStack> getArmorSlots() { return List.of(); }
  }

  /** The game's own copy() leaves a container that grows into the one it came from. */
  static PalettedContainer<BlockState> copy(PalettedContainer<BlockState> from) {
    PalettedContainer<BlockState> c = new PalettedContainer<>(Block.BLOCK_STATE_REGISTRY, from.get(0, 0, 0), PalettedContainer.Strategy.SECTION_STATES);
    if (from.maybeHas(s -> s != from.get(0, 0, 0))) for (int y = 0; y < 16; y++) for (int z = 0; z < 16; z++) for (int x = 0; x < 16; x++) c.set(x, y, z, from.get(x, y, z));
    return c;
  }

  static Object call(Object o, Class<?> c, String name, Class<?>[] types, Object... args) throws Exception { return MovementFamily.open(c.getDeclaredMethod(name, types)).invoke(o, args); }

  static Object get(Object o, Class<?> c, String name) throws Exception { return MovementFamily.open(c.getDeclaredField(name)).get(o); }

  static void at(Entity e, double x, double y, double z) throws Exception {
    TrackingFamily.set(e, Entity.class, "position", new net.minecraft.world.phys.Vec3(x, y, z));
    TrackingFamily.set(e, Entity.class, "blockPosition", BlockPos.containing(x, y, z));
  }

  public static void main(String[] a) throws Throwable {
    java.io.PrintStream out = System.out;
    Land l = MovementFamily.land(Land.class, Path.of(a[1]));
    l.undo = new ArrayList<>();
    l.rate = new TickRateManager();
    l.rules = new GameRules();
    if (holders) { l.rules.getRule(GameRules.RULE_RANDOMTICKING).set(0, null); l.rules.getRule(GameRules.RULE_DOMOBSPAWNING).set(false, null); }
    TrackingFamily.set(l, Level.class, "random", RandomSource.create(1));
    l.data = (WritableLevelData) Proxy.newProxyInstance(TickFamily.class.getClassLoader(), new Class<?>[] { WritableLevelData.class }, (p, m, x) -> m.getName().equals("getGameTime") ? (Object) l.time : null);
    TrackingFamily.set(l, ServerLevel.class, "customSpawners", List.of((CustomSpawner) (w, enemies, friendlies) -> { saw(enemies ? 3 : 5); return 0; }));
    PathFamily.Chunks source = l.source = TrackingFamily.blank(Chunks.class);
    source.land = l;
    TrackingFamily.set(l, ServerLevel.class, "chunkSource", source);
    ChunkMap map = TrackingFamily.blank(ChunkMap.class);
    TrackingFamily.set(source, ServerChunkCache.class, "level", l);
    TrackingFamily.set(source, ServerChunkCache.class, "chunkMap", map);
    MovementFamily.open(ServerChunkCache.class.getDeclaredField("spawnEnemies")).setBoolean(source, true);
    MovementFamily.open(ServerChunkCache.class.getDeclaredField("spawnFriendlies")).setBoolean(source, true);

    Class<?> dm = DistanceManager.class, near = Class.forName("net.minecraft.server.level.DistanceManager$FixedPlayerDistanceChunkTracker");
    DistanceManager distances = (DistanceManager) TrackingFamily.blank(Class.forName("net.minecraft.server.level.ChunkMap$DistanceManager"));
    TrackingFamily.set(map, ChunkMap.class, "distanceManager", distances);
    TrackingFamily.set(source, ServerChunkCache.class, "distanceManager", distances);
    TrackingFamily.set(distances, dm, "playersPerChunk", new Long2ObjectOpenHashMap<>());
    TrackingFamily.set(distances, dm, "forcedTickets", new Long2ObjectOpenHashMap<>());
    Constructor<?> k = MovementFamily.open(near.getDeclaredConstructor(dm, int.class));
    Object tracker = k.newInstance(distances, 8);
    TrackingFamily.set(distances, dm, "naturalSpawnChunkCounter", tracker);
    TickingTracker ticking = new TickingTracker();
    TrackingFamily.set(distances, dm, "tickingTicketsTracker", ticking);
    @SuppressWarnings("unchecked") Long2ObjectMap<it.unimi.dsi.fastutil.objects.ObjectSet<ServerPlayer>> perChunk = (Long2ObjectMap<it.unimi.dsi.fastutil.objects.ObjectSet<ServerPlayer>>) get(distances, dm, "playersPerChunk");

    PersistentEntitySectionManager<Entity> entities = TrackingFamily.blank(PersistentEntitySectionManager.class);
    Long2ObjectMap<Visibility> visible = new Long2ObjectOpenHashMap<>();
    visible.defaultReturnValue(Visibility.HIDDEN);
    TrackingFamily.set(entities, PersistentEntitySectionManager.class, "chunkVisibility", visible);
    TrackingFamily.set(entities, PersistentEntitySectionManager.class, "sectionStorage", l.sections);
    TrackingFamily.set(entities, PersistentEntitySectionManager.class, "chunksToUnload", new LongOpenHashSet());
    Long2ObjectOpenHashMap<Object> loaded = new Long2ObjectOpenHashMap<>();
    loaded.defaultReturnValue(Class.forName("net.minecraft.world.level.entity.PersistentEntitySectionManager$ChunkLoadStatus").getEnumConstants()[2]);
    TrackingFamily.set(entities, PersistentEntitySectionManager.class, "chunkLoadStatuses", loaded);
    TrackingFamily.set(l, ServerLevel.class, "entityManager", entities);

    // NeoForge's own mod registers the kinds of fluid; no mod runs here
    SurroundingsFamily.kind(net.neoforged.neoforge.common.NeoForgeMod.EMPTY_TYPE, net.neoforged.neoforge.fluids.FluidType.Properties.create());
    SurroundingsFamily.kind(net.neoforged.neoforge.common.NeoForgeMod.WATER_TYPE, net.neoforged.neoforge.fluids.FluidType.Properties.create());
    SurroundingsFamily.kind(net.neoforged.neoforge.common.NeoForgeMod.LAVA_TYPE, net.neoforged.neoforge.fluids.FluidType.Properties.create());
    Biome biome = TrackingFamily.blank(Biome.class);
    TrackingFamily.set(biome, Biome.class, "mobSettings", MobSpawnSettings.EMPTY);
    for (Field f : Biome.class.getDeclaredFields()) if (f.getName().equals("modifiableBiomeInfo")) // NeoForge's
      TrackingFamily.set(biome, Biome.class, f.getName(), new net.neoforged.neoforge.common.world.ModifiableBiomeInfo(new net.neoforged.neoforge.common.world.ModifiableBiomeInfo.BiomeInfo(null, null, null, MobSpawnSettings.EMPTY)));
    IdMapper<Holder<Biome>> biomes = new IdMapper<>();
    Holder<Biome> only = Holder.direct(biome);
    biomes.add(only);
    l.wide = new LevelChunk[SIDE * SIDE];
    var light = new net.minecraft.world.level.lighting.LevelLightEngine(l.world, true, true);
    Long2ObjectLinkedOpenHashMap<ChunkHolder> all = new Long2ObjectLinkedOpenHashMap<>();
    for (int z = 0; z < SIDE; z++) for (int x = 0; x < SIDE; x++) {
      LevelChunkSection[] from = l.chunks[z % TILE * TILE + x % TILE].getSections(), own = new LevelChunkSection[from.length];
      for (int i = 0; i < own.length; i++) own[i] = new LevelChunkSection(copy(from[i].getStates()), null);
      LevelChunk c = l.wide[z * SIDE + x] = TrackingFamily.blank(LevelChunk.class);
      TrackingFamily.set(c, ChunkAccess.class, "sections", own);
      TrackingFamily.set(c, ChunkAccess.class, "levelHeightAccessor", LightingFamily.HEIGHTS);
      TrackingFamily.set(c, LevelChunk.class, "level", l);
      ChunkPos p = new ChunkPos(x, z);
      TrackingFamily.set(c, ChunkAccess.class, "chunkPos", p);
      TrackingFamily.set(c, ChunkAccess.class, "heightmaps", new EnumMap<>(Heightmap.Types.class));
      for (LevelChunkSection s : c.getSections()) TrackingFamily.set(s, LevelChunkSection.class, "biomes", new PalettedContainer<>(biomes, only, PalettedContainer.Strategy.SECTION_BIOMES));
      Heightmap.primeHeightmaps(c, EnumSet.of(Heightmap.Types.WORLD_SURFACE));
      ChunkHolder h = HOLD[z * SIDE + x] = holders ? real(c, light) : TrackingFamily.blank(Holder1.class);
      TrackingFamily.set(h, ChunkHolder.class, "tickingChunkFuture", CompletableFuture.completedFuture(ChunkResult.of(c)));
      TrackingFamily.set(h, ChunkHolder.class, "fullChunkFuture", CompletableFuture.completedFuture(ChunkResult.of(c)));
      all.put(p.toLong(), h);
      visible.put(p.toLong(), (x + z) % 11 == 0 ? Visibility.TRACKED : Visibility.TICKING);
      call(ticking, TickingTracker.class, "setLevel", new Class<?>[] { long.class, int.class }, p.toLong(), (x * 3 + z) % 13 == 0 ? 33 : 31);
    }
    PlayerMap people = new PlayerMap();
    TrackingFamily.set(map, ChunkMap.class, "playerMap", people);
    Walker[] walkers = new Walker[PLAYERS];
    Random place = new Random(5);
    double[] sx = new double[PLAYERS], sz = new double[PLAYERS];
    for (int i = 0; i < PLAYERS; i++) {
      walkers[i] = TrackingFamily.entity(Walker.class, EntityType.PLAYER, i + 1);
      walkers[i].ghost = i % 5 == 4;
      sx[i] = place.nextDouble() * SIDE * 14;
      sz[i] = place.nextDouble() * SIDE * 14;
      people.addPlayer(walkers[i], false);
    }
    l.beasts = new ArrayList<>();
    for (int i = 0; i < BEASTS; i++) {
      Beast b = TrackingFamily.entity(Beast.class, EntityType.ZOMBIE, 100 + i);
      at(b, place.nextDouble() * SIDE * 16, 64, place.nextDouble() * SIDE * 16);
      l.beasts.add(b);
    }
    BlockState[] placed = { Blocks.STONE.defaultBlockState(), Blocks.AIR.defaultBlockState(), Blocks.GRASS_BLOCK.defaultBlockState(), Blocks.OAK_LEAVES.defaultBlockState().setValue(LeavesBlock.PERSISTENT, true), Blocks.GLASS.defaultBlockState(), Blocks.SUGAR_CANE.defaultBlockState(), Blocks.LAVA.defaultBlockState(), Blocks.PISTON.defaultBlockState() };
    Method tick = MovementFamily.open(ServerChunkCache.class.getDeclaredMethod("tickChunks"));
    java.lang.invoke.MethodHandle run = java.lang.invoke.MethodHandles.privateLookupIn(ServerChunkCache.class, java.lang.invoke.MethodHandles.lookup()).unreflect(tick);
    Meter m = null;
    Set<String> digests = new HashSet<>();
    for (int lap = 0; lap < LAPS; lap++) {
      if (lap <= LAPS / 2) m = new Meter();
      if (holders) for (int i = 0; i < HOLD.length; i++) HOLD[i].broadcastChanges(l.wide[i]);
      Random r = new Random(5);
      seen = 1;
      Arrays.fill(found, 0);
      l.time = 1000;
      l.storm = false;
      l.random.setSeed(77);
      MovementFamily.open(Level.class.getDeclaredField("randValue")).setInt(l, 12345);
      MovementFamily.open(ServerChunkCache.class.getDeclaredField("lastInhabitedUpdate")).setLong(source, 999);
      for (LevelChunk c : l.wide) c.setInhabitedTime(0);
      l.undo.clear();
      for (int t = 0; t < TICKS; t++) {
        l.time += 1 + (t == 30 ? 169 : 0);
        l.storm = t > 40;
        for (int i = 0; i < PLAYERS; i++) {
          long was = walkers[i].blockPosition() == null ? 0 : new ChunkPos(walkers[i].blockPosition()).toLong();
          at(walkers[i], sx[i] + t * 1.3, 70, sz[i] + t * (i % 3));
          long now = new ChunkPos(walkers[i].blockPosition()).toLong();
          if (now == was && t > 0) continue;
          var left = perChunk.get(was);
          if (left != null) { left.remove(walkers[i]); if (left.isEmpty()) { perChunk.remove(was); call(tracker, near.getSuperclass(), "update", new Class<?>[] { long.class, int.class, boolean.class }, was, Integer.MAX_VALUE, false); } }
          perChunk.computeIfAbsent(now, q -> new it.unimi.dsi.fastutil.objects.ObjectOpenHashSet<>()).add(walkers[i]);
          call(tracker, near.getSuperclass(), "update", new Class<?>[] { long.class, int.class, boolean.class }, now, 0, true);
        }
        if (t % 8 == 0) { // some chunks leave, those that left come back
          Long2ObjectLinkedOpenHashMap<ChunkHolder> some = all.clone();
          for (int i = 0; i < 9; i++) some.remove(ChunkPos.asLong(r.nextInt(SIDE), r.nextInt(SIDE)));
          TrackingFamily.set(map, ChunkMap.class, "visibleChunkMap", some);
        }
        if (t % 5 == 0) entities.updateChunkStatus(new ChunkPos(r.nextInt(SIDE), r.nextInt(SIDE)), t % 10 == 0 ? Visibility.TRACKED : Visibility.TICKING);
        for (int i = 0; i < 40; i++) {
          int x = r.nextInt(SIDE * 16), z = r.nextInt(SIDE * 16);
          l.put(new BlockPos(x, i % 4 == 0 ? r.nextInt(120) - 60 : l.getChunk(x >> 4, z >> 4).getHeight(Heightmap.Types.WORLD_SURFACE, x, z) + r.nextInt(2), z), placed[r.nextInt(placed.length)]);
        }
        if (holders) for (int i = 0; i < 6; i++) HOLD[r.nextInt(SIDE * SIDE)].sectionLightChanged(i % 2 == 0 ? LightLayer.SKY : LightLayer.BLOCK, r.nextInt(20) - 3);
        m.start0(t == 0);
        run.invokeExact((ServerChunkCache) source);
        m.pause();
        saw(l.random.nextLong());
        saw(MovementFamily.open(Level.class.getDeclaredField("randValue")).getInt(l));
      }
      m.stop0();
      for (LevelChunk c : l.wide) { saw(c.getInhabitedTime()); if (c.getInhabitedTime() > 0) found[4]++; else found[5]++; }
      ArrayList<Object[]> back = new ArrayList<>(l.undo);
      Collections.reverse(back);
      for (Object[] u : back) l.put((BlockPos) u[0], (BlockState) u[1]);
      for (int z = 0; z < SIDE; z++) for (int x = 0; x < SIDE; x++) entities.updateChunkStatus(new ChunkPos(x, z), (x + z) % 11 == 0 ? Visibility.TRACKED : Visibility.TICKING);
      digests.add(Long.toHexString(seen));
    }
    System.setOut(out);
    System.err.println("found: spawn attempts, weather, blocks set by ticks, chunks sent, chunks that ticked, that never did " + Arrays.toString(found));
    for (int i = holders ? 3 : 0; i < 5; i++) if (found[i] == 0) throw new Error("something never happened: " + Arrays.toString(found));
    m.print(holders ? "chunk-tick.idle-chunks" : "chunk-tick.walk", TICKS, digests.size() == 1 ? digests.iterator().next() : "CHANGED-BETWEEN-LAPS");
    System.exit(0);
  }

  static class Chunks extends PathFamily.Chunks { @Override public net.minecraft.world.level.chunk.ChunkGenerator getGenerator() { return null; } }
}
