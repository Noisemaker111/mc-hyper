// The surface step of new land through the game's own generator: vanilla 1.21.1's rules for the overworld, the nether and the end on terrain the game made, in the biomes it puts there. Groups of
// chunks are looked for where the game's extra code runs too (pillars of the badlands, icebergs, swamps). One part adds a rule only its maker can answer, as a mod's.
import java.lang.reflect.*;
import java.nio.ByteBuffer;
import java.security.MessageDigest;
import java.util.*;
import java.util.function.Predicate;
import net.minecraft.core.*;
import net.minecraft.core.registries.Registries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.level.WorldGenRegion;
import net.minecraft.util.KeyDispatchDataCodec;
import net.minecraft.world.level.*;
import net.minecraft.world.level.biome.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.levelgen.*;
import net.minecraft.world.level.levelgen.blending.Blender;
import net.minecraft.world.level.levelgen.structure.*;

public class SurfaceFamily {
  static final int SIDE = 4, LAPS = 12;

  /** Answers for biomes from the chunks at hand, as a region under way does. */
  static class Region extends WorldGenRegion {
    Map<Long, ChunkAccess> all;
    Region() { super(null, null, null, null); } // never run: allocated without it
    @Override public ChunkAccess getChunk(int x, int z, ChunkStatus s, boolean must) { return all.get(ChunkPos.asLong(x, z)); }
    @Override public Holder<Biome> getUncachedNoiseBiome(int x, int y, int z) { throw new IllegalStateException("a chunk is missing"); }
  }

  static class Rules extends SurfaceRules {
    /** What each chunk's last pass asked, in order; a chunk that is checked is passed twice, and one where nothing is asked does not count. */
    static final Map<Object, long[]> ASKED = new LinkedHashMap<>();
    static long asked() { long h = 0; for (long[] v : ASKED.values()) if (v[0] != 0) h = h * 31 + v[0]; return h; }
    /** A mod's rule: looks at where the block is and what it has around it. */
    record Odd(BlockState state) implements RuleSource {
      @Override public KeyDispatchDataCodec<? extends RuleSource> codec() { return null; }
      @Override public SurfaceRule apply(Context c) { try { long[] asked = { 0 }; ASKED.put(open(Context.class, "chunk").get(c), asked); return (x, y, z) -> { asked[0] = asked[0] * 31 + x * 7 + y * 5 + z; return (x * 31 + y * 17 + z) % 97 == 0 ? state : null; }; } catch (Exception e) { throw new IllegalStateException(e); } }
    }
    static RuleSource with(RuleSource stock) {
      return sequence(ifTrue(isBiome(Biomes.PLAINS, Biomes.FOREST, Biomes.DESERT, Biomes.SNOWY_PLAINS), ifTrue(stoneDepthCheck(6, true, net.minecraft.world.level.levelgen.placement.CaveSurface.FLOOR), new Odd(Blocks.EMERALD_BLOCK.defaultBlockState()))), stock);
    }
  }

  /** The game's own copy grows the container it was made from. */
  static PalettedContainer<BlockState> copy(PalettedContainer<BlockState> of) {
    var buf = new net.minecraft.network.FriendlyByteBuf(io.netty.buffer.Unpooled.buffer());
    of.write(buf);
    PalettedContainer<BlockState> to = of.recreate();
    to.read(buf);
    return to;
  }

  static <T> Field open(Class<T> c, String n) throws Exception { Field f = c.getDeclaredField(n); f.setAccessible(true); return f; }

  public static void main(String[] a) throws Exception {
    net.minecraft.SharedConstants.tryDetectVersion();
    net.minecraft.server.Bootstrap.bootStrap();
    HolderLookup.Provider reg = VanillaRegistries.createLookup();
    MappedRegistry<Biome> biomes = new MappedRegistry<>(Registries.BIOME, com.mojang.serialization.Lifecycle.stable());
    reg.lookupOrThrow(Registries.BIOME).listElements().forEach(h -> biomes.register(h.key(), h.value(), RegistrationInfo.BUILT_IN));
    biomes.freeze(); // a holder has no value before
    Map<ResourceKey<Biome>, Holder<Biome>> own = new HashMap<>();
    StructureManager none = new StructureManager(null, null, null) {
      @Override public List<StructureStart> startsForStructure(ChunkPos p, Predicate<Structure> f) { return List.of(); }
    };
    Method fill = NoiseBasedChunkGenerator.class.getDeclaredMethod("doFill", Blender.class, StructureManager.class, RandomState.class, ChunkAccess.class, int.class, int.class);
    fill.setAccessible(true);
    Field noiseChunk = open(ChunkAccess.class, "noiseChunk"), rules = open(NoiseGeneratorSettings.class, "surfaceRule");
    var presets = reg.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST);
    for (String part : new String[] { "overworld", "modded", "nether", "end" }) {
      var key = part.equals("nether") ? NoiseGeneratorSettings.NETHER : part.equals("end") ? NoiseGeneratorSettings.END : NoiseGeneratorSettings.OVERWORLD;
      var stock = reg.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(key);
      NoiseGeneratorSettings o = stock.value();
      Holder<NoiseGeneratorSettings> settings = !part.equals("modded") ? stock : Holder.direct(new NoiseGeneratorSettings(o.noiseSettings(), o.defaultBlock(), o.defaultFluid(), o.noiseRouter(), Rules.with(o.surfaceRule()), o.spawnTarget(), o.seaLevel(), o.disableMobGeneration(), o.isAquifersEnabled(), o.oreVeinsEnabled(), o.useLegacyRandomSource()));
      BiomeSource source = part.equals("end") ? TheEndBiomeSource.create(reg.lookupOrThrow(Registries.BIOME))
        : MultiNoiseBiomeSource.createFromPreset(presets.getOrThrow(part.equals("nether") ? MultiNoiseBiomeSourceParameterLists.NETHER : MultiNoiseBiomeSourceParameterLists.OVERWORLD));
      NoiseSettings n = o.noiseSettings();
      LevelHeightAccessor height = LevelHeightAccessor.create(n.minY(), n.height());
      NoiseBasedChunkGenerator gen = new NoiseBasedChunkGenerator(source, settings);
      RandomState random = RandomState.create(reg.asGetterLookup(), key, 12345L);
      // where to look: around the middle, and one group for each biome found on a wide grid
      Map<String, ChunkPos> at = new LinkedHashMap<>();
      if (!part.equals("end")) at.put("middle", new ChunkPos(0, 0));
      for (int x = -60; x < 60; x++) for (int z = -60; z < 60; z++) {
        Holder<Biome> b = source.getNoiseBiome(x * 32, n.minY() / 4 + n.height() / 8 * (part.equals("overworld") || part.equals("modded") ? 1 : 0) + 8, z * 32, random.sampler());
        at.putIfAbsent(b.unwrapKey().get().location().getPath(), new ChunkPos(x * 8, z * 8));
      }
      List<ChunkPos> groups = new ArrayList<>();
      for (String s : new String[] { "middle", "eroded_badlands", "badlands", "frozen_ocean", "deep_frozen_ocean", "swamp", "mangrove_swamp", "windswept_savanna", "desert", "snowy_plains", "jagged_peaks", "stony_peaks", "beach", "forest", "plains", "taiga", "ocean" }) if (at.containsKey(s) && !part.equals("nether")) groups.add(at.get(s));
      for (var e : at.entrySet()) if (groups.size() < (part.equals("overworld") ? 14 : part.equals("modded") ? 8 : 6) && !groups.contains(e.getValue())) groups.add(e.getValue());
      if (part.equals("modded")) groups = groups.subList(Math.max(0, groups.size() - 8), groups.size());
      Map<Long, ChunkAccess> made = new HashMap<>();
      List<ChunkAccess> land = new ArrayList<>();
      for (ChunkPos g : groups) for (int x = -1; x <= SIDE; x++) for (int z = -1; z <= SIDE; z++) {
        ChunkPos p = new ChunkPos(g.x + x, g.z + z);
        if (made.containsKey(p.toLong())) continue;
        ProtoChunk c = new ProtoChunk(p, UpgradeData.EMPTY, height, biomes, null);
        c.fillBiomesFromNoise((qx, qy, qz, s) -> { Holder<Biome> b = source.getNoiseBiome(qx, qy, qz, s); return own.computeIfAbsent(b.unwrapKey().get(), biomes::getHolderOrThrow); }, random.sampler());
        c.setPersistedStatus(ChunkStatus.NOISE);
        made.put(p.toLong(), c);
        if (x < 0 || z < 0 || x == SIDE || z == SIDE) continue;
        fill.invoke(gen, Blender.empty(), none, random, c, Math.floorDiv(n.minY(), n.getCellHeight()), Math.floorDiv(n.height(), n.getCellHeight()));
        land.add(c);
      }
      Region region = TrackingFamily.blank(Region.class);
      region.all = made;
      BiomeManager manager = new BiomeManager(region, BiomeManager.obfuscateSeed(12345L));
      WorldGenerationContext context = new WorldGenerationContext(gen, height);
      Meter t = null;
      String first = null;
      long asked = 0;
      for (int lap = 0; lap < LAPS; lap++) {
        if (lap <= LAPS / 2) t = new Meter();
        List<ProtoChunk> now = new ArrayList<>();
        for (ChunkAccess c : land) {
          LevelChunkSection[] s = new LevelChunkSection[c.getSections().length];
          for (int i = 0; i < s.length; i++) s[i] = new LevelChunkSection(copy(c.getSection(i).getStates()), c.getSection(i).getBiomes());
          ProtoChunk p = new ProtoChunk(c.getPos(), UpgradeData.EMPTY, s, new net.minecraft.world.ticks.ProtoChunkTicks<>(), new net.minecraft.world.ticks.ProtoChunkTicks<>(), height, biomes, null);
          for (var h : c.getHeightmaps()) p.setHeightmap(h.getKey(), h.getValue().getRawData());
          p.setPersistedStatus(ChunkStatus.NOISE);
          noiseChunk.set(p, noiseChunk.get(c));
          now.add(p);
        }
        Rules.ASKED.clear();
        t.start();
        for (ProtoChunk c : now) gen.buildSurface(c, context, random, none, manager, biomes, Blender.empty());
        t.stop();
        if (lap != 0 && lap != LAPS - 1) continue;
        asked = Rules.asked();
        String d = digest(now) + asked;
        if (first == null) first = d; else if (!first.equals(d)) first = "CHANGED-BETWEEN-LAPS";
      }
      t.print("worldgen-chunks.surface-" + part, land.size(), first);
    }
    System.exit(0);
  }

  static String digest(List<ProtoChunk> made) throws Exception {
    MessageDigest d = MessageDigest.getInstance("SHA-256");
    ByteBuffer b = ByteBuffer.allocate(16384);
    Field[] counts = { open(LevelChunkSection.class, "nonEmptyBlockCount"), open(LevelChunkSection.class, "tickingBlockCount"), open(LevelChunkSection.class, "tickingFluidCount") };
    for (ProtoChunk c : made) {
      for (LevelChunkSection s : c.getSections()) {
        b.clear();
        for (int i = 0; i < 4096; i++) b.putInt(Block.getId(s.getBlockState(i & 15, i >> 8, i >> 4 & 15)));
        d.update(b.array());
        // the palette's order is what the chunk's file and packet carry
        var buf = new net.minecraft.network.FriendlyByteBuf(io.netty.buffer.Unpooled.buffer());
        s.getStates().write(buf);
        d.update(buf.array(), 0, buf.writerIndex());
        for (Field f : counts) d.update((byte) f.getShort(s));
        for (Field f : counts) d.update((byte) (f.getShort(s) >> 8));
      }
      for (var h : c.getHeightmaps()) for (long v : h.getValue().getRawData()) d.update(ByteBuffer.allocate(8).putLong(0, v).array());
      for (var l : c.getPostProcessing()) d.update((l == null ? "-" : l.toString()).getBytes());
    }
    return HexFormat.of().formatHex(d.digest());
  }
}
