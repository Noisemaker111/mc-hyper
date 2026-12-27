// The game's own attempts to spawn creatures (NaturalSpawner.spawnCategoryForPosition) all over a saved region at night: monsters, animals and water creatures of real biomes, among
// structures with creatures of their own, in caves, water and rock, once with nobody listening for a place's list of creatures and once with a mod that hears and changes it.
import java.nio.file.Path;
import java.util.*;
import it.unimi.dsi.fastutil.longs.*;
import net.minecraft.core.*;
import net.minecraft.core.registries.Registries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.level.*;
import net.minecraft.util.RandomSource;
import net.minecraft.util.random.WeightedRandomList;
import net.minecraft.world.*;
import net.minecraft.world.entity.*;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.level.*;
import net.minecraft.world.level.biome.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.dimension.*;
import net.minecraft.world.level.levelgen.*;
import net.minecraft.world.level.levelgen.structure.*;
import net.minecraft.world.level.levelgen.structure.pieces.PiecesContainer;
import net.neoforged.neoforge.common.NeoForge;
import net.neoforged.neoforge.event.level.LevelEvent;

public class SpawnFamily {
  static final int TRIES = 30000, LAPS = 12, SIDE = LightingFamily.SIDE;
  static long seen;
  static final long[] found = new long[6];
  static void saw(long v) { seen = seen * 0x100000001b3L ^ v; }

  static class Land extends MovementFamily.Land {
    PathFamily.Chunks source;
    StructureManager structures;
    BiomeManager biomes;
    DimensionType type;
    TickFamily.Walker near;
    boolean thunder;
    @Override public ServerChunkCache getChunkSource() { return source; }
    @Override public StructureManager structureManager() { return structures; }
    @Override public BiomeManager getBiomeManager() { return biomes; }
    @Override public Holder<Biome> getNoiseBiome(int x, int y, int z) { LevelChunk c = at(x >> 2, z >> 2); return c.getNoiseBiome(x, y, z); }
    /** Past the edge of the region is its last chunk. */
    LevelChunk at(int x, int z) { return chunks[Math.clamp(z, 0, SIDE - 1) * SIDE + Math.clamp(x, 0, SIDE - 1)]; }
    @Override public LevelChunk getChunk(int x, int z) { return at(x, z); }
    @Override public ChunkAccess getChunk(int x, int z, ChunkStatus s, boolean load) { return at(x, z); }
    @Override public boolean hasChunk(int x, int z) { return true; }
    @Override public DimensionType dimensionType() { return type; }
    @Override public Difficulty getDifficulty() { return Difficulty.NORMAL; }
    @Override public BlockPos getSharedSpawnPos() { return new BlockPos(9999, 0, 9999); }
    @Override public boolean isNaturalSpawningAllowed(BlockPos p) { return true; }
    @Override public boolean isThundering() { return thunder; }
    net.minecraft.world.level.storage.LevelData data;
    @Override public long getSeed() { return 42; }
    @Override public net.minecraft.world.level.storage.LevelData getLevelData() { return data; }
    @Override public int getSeaLevel() { return 63; }
    @Override public Player getNearestPlayer(double x, double y, double z, double far, boolean spectators) { found[0]++; try { TickFamily.at(near, x + 41, y, z); } catch (Exception e) { throw new Error(e); } return near; }
    @Override public int getBrightness(LightLayer l, BlockPos p) { return p.getY() > 60 ? l == LightLayer.SKY ? 12 : 0 : 0; }
    @Override public int getMaxLocalRawBrightness(BlockPos p) { return p.getY() > 60 ? 1 : 0; }
    @Override public int getMaxLocalRawBrightness(BlockPos p, int less) { return p.getY() > 60 ? 1 : 0; }
    @Override public int getRawBrightness(BlockPos p, int less) { return p.getY() > 60 ? 9 : 0; }
    @Override public boolean noCollision(net.minecraft.world.phys.AABB b) { return !getBlockState(BlockPos.containing(b.getCenter())).isSolid(); }
  }

  static class Den extends Structure {
    Den(StructureSettings s) { super(s); }
    @Override protected Optional<GenerationStub> findGenerationPoint(GenerationContext c) { return Optional.empty(); }
    @Override public StructureType<?> type() { return StructureType.SWAMP_HUT; }
  }

  static class Room extends StructurePiece {
    Room(BoundingBox b) { super(net.minecraft.world.level.levelgen.structure.pieces.StructurePieceType.SWAMPLAND_HUT, 0, b); }
    @Override protected void addAdditionalSaveData(net.minecraft.world.level.levelgen.structure.pieces.StructurePieceSerializationContext c, net.minecraft.nbt.CompoundTag t) {}
    @Override public void postProcess(WorldGenLevel l, StructureManager m, ChunkGenerator g, RandomSource r, BoundingBox b, ChunkPos c, BlockPos p) {}
  }

  static class Maker extends FlatLevelSource { Maker() { super(null); } } // never run: allocated without it

  static class Source extends PathFamily.Chunks {
    ChunkGenerator maker;
    @Override public ChunkGenerator getGenerator() { return maker; }
  }

  public static void main(String[] a) throws Throwable {
    java.io.PrintStream out = System.out;
    Land l = MovementFamily.land(Land.class, Path.of(a[1]));
    Source source = TrackingFamily.blank(Source.class);
    source.land = l;
    source.maker = TrackingFamily.blank(Maker.class);
    l.source = source;
    TrackingFamily.set(l, Level.class, "random", RandomSource.create(1));
    SurroundingsFamily.kind(net.neoforged.neoforge.common.NeoForgeMod.EMPTY_TYPE, net.neoforged.neoforge.fluids.FluidType.Properties.create());
    SurroundingsFamily.kind(net.neoforged.neoforge.common.NeoForgeMod.WATER_TYPE, net.neoforged.neoforge.fluids.FluidType.Properties.create());
    SurroundingsFamily.kind(net.neoforged.neoforge.common.NeoForgeMod.LAVA_TYPE, net.neoforged.neoforge.fluids.FluidType.Properties.create());
    l.data = (net.minecraft.world.level.storage.WritableLevelData) java.lang.reflect.Proxy.newProxyInstance(SpawnFamily.class.getClassLoader(), new Class<?>[] { net.minecraft.world.level.storage.WritableLevelData.class }, (p, m, x) -> m.getReturnType() == long.class ? (Object) 18000L : null);
    NeoForge.EVENT_BUS.start();
    HolderLookup.Provider all = VanillaRegistries.createLookup();
    l.type = all.lookupOrThrow(Registries.DIMENSION_TYPE).getOrThrow(BuiltinDimensionTypes.OVERWORLD).value();
    HolderGetter<Biome> of = all.lookupOrThrow(Registries.BIOME);
    IdMapper<Holder<Biome>> ids = new IdMapper<>();
    List<Holder<Biome>> kinds = new ArrayList<>();
    for (ResourceKey<Biome> k : List.of(Biomes.PLAINS, Biomes.SWAMP, Biomes.FOREST, Biomes.LUSH_CAVES, Biomes.RIVER, Biomes.DRIPSTONE_CAVES)) { kinds.add(of.getOrThrow(k)); ids.add(of.getOrThrow(k)); }
    Random r = new Random(5);
    @SuppressWarnings("unchecked") Den[] dens = { // one of each way to say where: the whole of it, or its pieces
      new Den(new Structure.StructureSettings(HolderSet.empty(), Map.of(MobCategory.MONSTER, new StructureSpawnOverride(StructureSpawnOverride.BoundingBoxType.PIECE, WeightedRandomList.create(new MobSpawnSettings.SpawnerData(EntityType.PILLAGER, 1, 1, 1), new MobSpawnSettings.SpawnerData(EntityType.WITCH, 2, 1, 2)))), GenerationStep.Decoration.SURFACE_STRUCTURES, TerrainAdjustment.NONE)),
      new Den(new Structure.StructureSettings(HolderSet.empty(), Map.of(MobCategory.CREATURE, new StructureSpawnOverride(StructureSpawnOverride.BoundingBoxType.STRUCTURE, WeightedRandomList.create(new MobSpawnSettings.SpawnerData(EntityType.CAT, 1, 1, 1)))), GenerationStep.Decoration.SURFACE_STRUCTURES, TerrainAdjustment.NONE)) };
    for (int z = 0; z < SIDE; z++) for (int x = 0; x < SIDE; x++) {
      LevelChunk c = l.chunks[z * SIDE + x];
      TrackingFamily.set(c, ChunkAccess.class, "chunkPos", new ChunkPos(x, z));
      TrackingFamily.set(c, ChunkAccess.class, "structureStarts", new HashMap<>());
      TrackingFamily.set(c, ChunkAccess.class, "structuresRefences", new HashMap<>());
      for (LevelChunkSection s : c.getSections()) {
        PalettedContainer<Holder<Biome>> b = new PalettedContainer<>(ids, kinds.get((x / 5 + z / 7) % 3), PalettedContainer.Strategy.SECTION_BIOMES);
        for (int i = 0; i < 20; i++) b.set(r.nextInt(4), r.nextInt(4), r.nextInt(4), kinds.get(r.nextInt(kinds.size())));
        TrackingFamily.set(s, LevelChunkSection.class, "biomes", b);
      }
    }
    for (int i = 0; i < 60; i++) {
      int x = r.nextInt(SIDE - 2), z = r.nextInt(SIDE - 2), y = r.nextInt(100) - 40;
      Den d = dens[i % 2];
      ChunkPos p = new ChunkPos(x, z);
      l.at(x, z).setStartForStructure(d, new StructureStart(d, p, 0, new PiecesContainer(List.of(new Room(new BoundingBox(x * 16, y, z * 16, x * 16 + 20, y + 40, z * 16 + 12)), new Room(new BoundingBox(x * 16 + 14, y, z * 16 + 14, x * 16 + 30, y + 12, z * 16 + 30))))));
      for (int k = 0; k < 4; k++) l.at(x + k % 2, z + k / 2).addReferenceForStructure(d, p.toLong());
    }
    l.structures = new StructureManager(l, new WorldOptions(1, true, false), null) { @Override public RegistryAccess registryAccess() { throw new Error("no fortress here"); } };
    l.biomes = new BiomeManager(l, 123456789L);
    l.near = TrackingFamily.entity(TickFamily.Walker.class, EntityType.PLAYER, 1);
    int[] top = new int[SIDE * SIDE * 256];
    for (int z = 0; z < SIDE * 16; z++) for (int x = 0; x < SIDE * 16; x++) { int y = 250; while (y > -60 && l.getBlockState(new BlockPos(x, y, z)).isAir()) y--; top[z * SIDE * 16 + x] = y + 1; }
    MobCategory[] sorts = { MobCategory.MONSTER, MobCategory.MONSTER, MobCategory.MONSTER, MobCategory.CREATURE, MobCategory.AMBIENT, MobCategory.AXOLOTLS, MobCategory.UNDERGROUND_WATER_CREATURE, MobCategory.WATER_CREATURE, MobCategory.WATER_AMBIENT };
    NaturalSpawner.SpawnPredicate never = (type, p, c) -> { found[1]++; saw(p.asLong() * 31 + EntityType.getKey(type).hashCode()); return false; }; // where it could spawn, no creature is made
    MobSpawnSettings.SpawnerData more = new MobSpawnSettings.SpawnerData(EntityType.ENDERMITE, 40, 1, 3);
    java.util.function.Consumer<LevelEvent.PotentialSpawns> mod = e -> {
      found[2]++;
      saw(e.getPos().asLong() * 7 + e.getSpawnerDataList().size() + e.getMobCategory().ordinal());
      if ((e.getPos().getX() & 7) == 0) e.setCanceled(true);
      else if ((e.getPos().getZ() & 3) == 0 && e.getMobCategory() == MobCategory.MONSTER) e.addSpawnerData(more);
    };
    for (int listened = 0; listened < 2; listened++) {
      if (listened == 1) NeoForge.EVENT_BUS.addListener(LevelEvent.PotentialSpawns.class, mod);
      Meter m = null;
      Set<String> digests = new HashSet<>();
      for (int lap = 0; lap < LAPS; lap++) {
        if (lap <= LAPS / 2) m = new Meter();
        seen = 1;
        Arrays.fill(found, 0);
        l.random.setSeed(77);
        l.thunder = false;
        Random where = new Random(9);
        BlockPos[] at = new BlockPos[TRIES];
        for (int i = 0; i < TRIES; i++) { int x = where.nextInt(SIDE * 16 - 64) + 32, z = where.nextInt(SIDE * 16 - 64) + 32; at[i] = new BlockPos(x, where.nextInt(top[z * SIDE * 16 + x] + 66) - 64, z); }
        m.start();
        for (int i = 0; i < TRIES; i++) NaturalSpawner.spawnCategoryForPosition(sorts[i % sorts.length], l, l.at(at[i].getX() >> 4, at[i].getZ() >> 4), at[i], never, (b, c) -> {});
        m.stop();
        saw(l.random.nextLong());
        digests.add(Long.toHexString(seen));
      }
      System.err.println("found: places tried, creatures that could spawn, lists a mod heard " + Arrays.toString(found));
      if (found[0] == 0 || found[1] == 0 || (found[2] == 0) != (listened == 0)) throw new Error("something never happened: " + Arrays.toString(found));
      System.setOut(out);
      m.print(listened == 0 ? "mob-spawn.place-check" : "mob-spawn.place-check-listened", TRIES, digests.size() == 1 ? digests.iterator().next() : "CHANGED-BETWEEN-LAPS");
    }
    System.exit(0);
  }
}
