// Density-function scorecard harness for vanilla 1.21.1 (Mojang names), Stage 4.2a.
//
// Bootstraps vanilla offline (no server, no world), builds the overworld NoiseRouter/
// RandomState for a seed, and runs the stock noise fill for the same chunk square as
// tools/chunks.ts (0..31 x 0..31 by default) into fresh ProtoChunks. The fill is
// NoiseBasedChunkGenerator's private doFill, invoked reflectively on the calling thread:
// the public fillFromNoise is only an async wrapper (Util.backgroundExecutor) around the
// same doFill, and this harness must time single-threaded work on one core. Structure
// beardifier input is empty (a StructureManager that reports no structure starts in any
// chunk, which is what a fresh chunk with no structures placed yet sees).
//
// Output: per-repeat and median/spread ns per chunk over the timed repeats (fill only,
// warm-up passes excluded), plus a checksum. The checksum mixes every block state the
// fill produced (Block.getId, in x/z chunk order, then section, y, z, x) and the router's
// finalDensity values sampled on the noise-cell grid (every cellWidth/cellHeight, offset
// by half a cell). Any faster evaluator must reproduce both parts bit for bit.
//
// --nodes prints the router's density-function node types and counts instead of timing.
// --dump <file> additionally writes the first timed repeat's noise fill to <file>: one
// little-endian u16 per block position (index of the block's registry name into the
// name table at <file>.names.txt, one name per line, line N = index N), in checksum
// traversal order (chunks x-major then z, sections bottom-to-top, then y, z, x).
// Block-state properties are not encoded; the comparable unit is the block name.
// See README.md for the full format and tools/density/compare.ts for the diff step.
package mchyper.density;

import java.io.BufferedOutputStream;
import java.io.OutputStream;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Comparator;
import java.util.IdentityHashMap;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import java.util.function.Predicate;
import net.minecraft.core.Holder;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.MappedRegistry;
import net.minecraft.core.Registry;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.resources.ResourceKey;
import net.minecraft.SharedConstants;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.StructureManager;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.Climate;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.chunk.ChunkAccess;
import net.minecraft.world.level.chunk.LevelChunkSection;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.chunk.UpgradeData;
import net.minecraft.world.level.dimension.DimensionType;
import net.minecraft.world.level.levelgen.DensityFunction;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.NoiseSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.blending.Blender;
import net.minecraft.world.level.levelgen.structure.Structure;
import net.minecraft.world.level.levelgen.structure.StructureStart;

public final class DensityBench {
  private DensityBench() {}

  private static final class Ctx {
    HolderLookup.Provider registries;
    RandomState randomState;
    NoiseGeneratorSettings settings;
    Registry<Biome> biomeRegistry;
    int minY;
    int height;
    NoiseSettings noiseSettings; // clamped to the same height accessor ProtoChunks use
    Method doFill;
    StructureManager structures;
    NoiseBasedChunkGenerator generator;
  }

  public static void main(String[] args) throws Exception {
    long seed = 12345L;
    int size = 32; // chunks per axis: size*size chunks, same square as tools/chunks.ts
    int repeats = 5;
    int warmup = 3;
    boolean nodes = false;
    String dump = null;
    for (int i = 0; i < args.length; i++) {
      switch (args[i]) {
        case "--nodes" -> nodes = true;
        case "--dump" -> {
          if (i + 1 >= args.length) throw new IllegalArgumentException("--dump needs a file path");
          dump = args[++i];
        }
        case "--seed" -> seed = Long.parseLong(args[++i]);
        case "--size" -> size = Integer.parseInt(args[++i]);
        case "--repeats" -> repeats = Integer.parseInt(args[++i]);
        case "--warmup" -> warmup = Integer.parseInt(args[++i]);
        default -> throw new IllegalArgumentException("unknown arg " + args[i]);
      }
    }
    if (size < 1 || repeats < 1 || warmup < 0) throw new IllegalArgumentException("bad size/repeats/warmup");
    if (nodes && dump != null) throw new IllegalArgumentException("--dump and --nodes are mutually exclusive");

    Ctx c = bootstrap(seed);
    if (nodes) {
      printNodes(c, seed);
      return;
    }

    int chunks = size * size;
    System.out.printf("density seed=%d chunks=%d (%dx%d) minY=%d height=%d cellWidth=%d cellHeight=%d warmup=%d repeats=%d%n",
        seed, chunks, size, size, c.minY, c.height, c.noiseSettings.getCellWidth(), c.noiseSettings.getCellHeight(), warmup, repeats);

    // Warm-up passes run the identical fill so JIT/GC settle before the timed repeats.
    // They are not checksummed: the timed repeats verify bit-exactness between themselves.
    for (int w = 0; w < warmup; w++) {
      fillPass(c, size);
      System.out.printf("warmup %d: done loadavg=%s%n", w + 1, loadavg());
    }

    // Full checksum (blocks + density) on the first timed repeat; block-only after that
    // (blocks already encode the density outcome, and single-point density sampling is
    // the expensive part). All repeats must agree on the block hash.
    double[] nsPerChunk = new double[repeats];
    String checksum = null;
    String blockChecksum = null;
    ChunkAccess[] dumpPass = null;
    for (int r = 0; r < repeats; r++) {
      ChunkAccess[] pass = new ChunkAccess[chunks];
      long t0 = System.nanoTime();
      fillInto(c, size, pass);
      long ns = System.nanoTime() - t0;
      if (r == 0) dumpPass = pass;
      nsPerChunk[r] = (double) ns / chunks;
      String sum = checksum(c, pass, size, r == 0);
      String blocks = sum.split("/")[0];
      if (blockChecksum == null) { blockChecksum = blocks; checksum = sum; }
      else if (!blockChecksum.equals(blocks)) throw new AssertionError("checksum changed between repeats: " + blockChecksum + " vs " + blocks);
      System.out.printf("repeat %d: %.1f ns/chunk (total %.3f s) checksum=%s loadavg=%s%n", r + 1, nsPerChunk[r], ns / 1e9, sum, loadavg());
    }

    double[] sorted = nsPerChunk.clone();
    Arrays.sort(sorted);
    double median = sorted[sorted.length / 2];
    System.out.printf("median_ns_per_chunk=%.1f spread_ns_per_chunk=[%.1f, %.1f] min=%.1f max=%.1f loadavg=%s%n",
        median, sorted[0], sorted[sorted.length - 1], sorted[0], sorted[sorted.length - 1], loadavg());
    System.out.printf("repeats_ns_per_chunk=%s%n", joinDoubles(nsPerChunk));
    System.out.println("checksum=" + checksum);
    // Outside every timed section (like the checksum): the dump is the first timed
    // repeat's fill, whose block hash the repeats above already verified.
    if (dump != null) writeDump(dumpPass, Path.of(dump));
  }

  /** Writes one little-endian u16 per block position: the index of the block's registry
   *  name in <file>.names.txt (one name per line, line N = index N, assigned in order of
   *  first appearance). Traversal is the checksum's: the pass array (chunks x-major then
   *  z), sections in getSections() order, then y, z, x. */
  private static void writeDump(ChunkAccess[] pass, Path file) throws Exception {
    if (file.getParent() != null) Files.createDirectories(file.getParent());
    Map<String, Integer> ids = new java.util.LinkedHashMap<>();
    long entries = 0;
    try (OutputStream out = new BufferedOutputStream(Files.newOutputStream(file), 1 << 20)) {
      for (ChunkAccess chunk : pass) {
        for (LevelChunkSection section : chunk.getSections()) {
          for (int y = 0; y < 16; y++) {
            for (int z = 0; z < 16; z++) {
              for (int x = 0; x < 16; x++) {
                String name = BuiltInRegistries.BLOCK.getKey(section.getBlockState(x, y, z).getBlock()).toString();
                Integer id = ids.get(name);
                if (id == null) {
                  if (ids.size() > 0xffff) throw new IllegalStateException("more than 65536 distinct block names in fill");
                  id = ids.size();
                  ids.put(name, id);
                }
                out.write(id & 0xff);
                out.write((id >>> 8) & 0xff);
                entries++;
              }
            }
          }
        }
      }
    }
    Path namesFile = file.resolveSibling(file.getFileName() + ".names.txt");
    StringBuilder names = new StringBuilder();
    for (String name : ids.keySet()) names.append(name).append('\n');
    Files.writeString(namesFile, names.toString());
    System.out.printf("dump=%s entries=%d chunks=%d names=%d sidecar=%s%n", file, entries, pass.length, ids.size(), namesFile);
  }

  /** /proc/loadavg's 1/5/15-minute loads, recorded next to every timing line so a busy
   *  box's numbers carry their own caveat. "?" when unreadable (non-Linux). */
  private static String loadavg() {
    try {
      String[] f = Files.readString(Path.of("/proc/loadavg")).trim().split("\\s+");
      return f[0] + "," + f[1] + "," + f[2];
    } catch (Exception e) {
      return "?";
    }
  }

  private static String joinDoubles(double[] xs) {
    StringBuilder sb = new StringBuilder();
    for (int i = 0; i < xs.length; i++) {
      if (i > 0) sb.append(',');
      sb.append(String.format("%.1f", xs[i]));
    }
    return sb.toString();
  }

  private static Ctx bootstrap(long seed) throws Exception {
    SharedConstants.tryDetectVersion(); // needs version.json on the classpath (run.ts puts it there)
    Bootstrap.bootStrap();
    Ctx c = new Ctx();
    c.registries = VanillaRegistries.createLookup();

    Holder<NoiseGeneratorSettings> settingsHolder =
        c.registries.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(NoiseGeneratorSettings.OVERWORLD);
    c.settings = settingsHolder.value();
    c.randomState = RandomState.create(c.registries.asGetterLookup(), NoiseGeneratorSettings.OVERWORLD, seed);

    Holder<DimensionType> dimHolder =
        c.registries.lookupOrThrow(Registries.DIMENSION_TYPE).getOrThrow(
            ResourceKey.create(Registries.DIMENSION_TYPE, Level.OVERWORLD.location()));
    c.minY = dimHolder.value().minY();
    c.height = dimHolder.value().height();
    c.noiseSettings = c.settings.noiseSettings().clampToHeightAccessor(LevelHeightAccessor.create(c.minY, c.height));

    // ProtoChunk sections need a real Registry<Biome> (their biome container defaults to
    // plains). VanillaRegistries exposes only a lookup wrapper, so re-register every
    // looked-up biome, in lookup order, into a MappedRegistry. doFill never reads biomes.
    HolderLookup.RegistryLookup<Biome> biomeLookup = c.registries.lookupOrThrow(Registries.BIOME);
    MappedRegistry<Biome> biomeRegistry = new MappedRegistry<>(Registries.BIOME, com.mojang.serialization.Lifecycle.stable());
    biomeLookup.listElements().forEach(holder -> biomeRegistry.register(holder.key(), holder.value(),
        net.minecraft.core.RegistrationInfo.BUILT_IN));
    c.biomeRegistry = biomeRegistry;

    c.generator = new NoiseBasedChunkGenerator(biomeSource(c), settingsHolder);

    // No structures exist in a fresh square, so the beardifier sees none.
    c.structures = new StructureManager(null, null, null) {
      @Override public List<StructureStart> startsForStructure(ChunkPos pos, Predicate<Structure> predicate) {
        return List.of();
      }
    };

    c.doFill = NoiseBasedChunkGenerator.class.getDeclaredMethod("doFill", Blender.class, StructureManager.class,
        RandomState.class, ChunkAccess.class, int.class, int.class);
    c.doFill.setAccessible(true);
    return c;
  }

  /** The overworld multi-noise biome source. The fill never consults it; it exists so the
   *  generator is built the way a server builds it. Falls back to an empty list. */
  private static MultiNoiseBiomeSource biomeSource(Ctx c) {
    var presets = c.registries.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST);
    var preset = presets.listElements()
        .filter(h -> h.key().location().getPath().contains("overworld"))
        .findFirst().orElse(null);
    if (preset != null) return MultiNoiseBiomeSource.createFromPreset(preset);
    // Not reached for vanilla 1.21.1; a one-entry list (plains) keeps the source valid.
    System.err.println("density: no overworld biome preset; using a plains-only biome source (unused by the fill)");
    Holder<Biome> plains = c.biomeRegistry.getHolderOrThrow(net.minecraft.world.level.biome.Biomes.PLAINS);
    Climate.ParameterPoint point = Climate.parameters(0f, 0f, 0f, 0f, 0f, 0f, 0f);
    return MultiNoiseBiomeSource.createFromList(new Climate.ParameterList<>(
        List.of(com.mojang.datafixers.util.Pair.of(point, plains))));
  }

  private static ChunkAccess[] fillPass(Ctx c, int size) throws Exception {
    ChunkAccess[] pass = new ChunkAccess[size * size];
    fillInto(c, size, pass);
    return pass;
  }

  /** Stock doFill for chunk (x, z) in 0..size-1, mirroring fillFromNoise's cell-row maths
   *  (firstCellY, cellCountY) so the reflective call is the exact fill a server performs. */
  private static void fillInto(Ctx c, int size, ChunkAccess[] pass) throws Exception {
    int firstCellY = Math.floorDiv(c.noiseSettings.minY(), c.noiseSettings.getCellHeight());
    int cellCountY = Math.floorDiv(c.noiseSettings.height(), c.noiseSettings.getCellHeight());
    LevelHeightAccessor heightAccessor = LevelHeightAccessor.create(c.minY, c.height);
    Blender blender = Blender.empty();
    int i = 0;
    for (int x = 0; x < size; x++) {
      for (int z = 0; z < size; z++) {
        ProtoChunk chunk = new ProtoChunk(new ChunkPos(x, z), UpgradeData.EMPTY, heightAccessor, c.biomeRegistry, null);
        try {
          c.doFill.invoke(c.generator, blender, c.structures, c.randomState, chunk, firstCellY, cellCountY);
        } catch (InvocationTargetException e) {
          if (e.getCause() instanceof Exception ex) throw ex;
          throw e;
        }
        pass[i++] = chunk;
      }
    }
  }

  /** FNV-1a (64-bit) over every filled block state, then (when withDensity) over
   *  finalDensity on the cell grid. Returns "blockHex/densityHex/combinedHex" so a
   *  mismatch localises to blocks or density; densityHex is "nodensity" when skipped. */
  private static String checksum(Ctx c, ChunkAccess[] pass, int size, boolean withDensity) {
    long blockHash = 0xcbf29ce484222325L;
    for (ChunkAccess chunk : pass) {
      for (LevelChunkSection section : chunk.getSections()) {
        for (int y = 0; y < 16; y++) {
          for (int z = 0; z < 16; z++) {
            for (int x = 0; x < 16; x++) {
              blockHash ^= Block.getId(section.getBlockState(x, y, z)) & 0xffffffffL;
              blockHash *= 0x100000001b3L;
            }
          }
        }
      }
    }

    if (!withDensity) return String.format("%016x/nodensity/%016x", blockHash, blockHash);
    DensityFunction finalDensity = c.randomState.router().finalDensity();
    int cw = c.noiseSettings.getCellWidth();
    int ch = c.noiseSettings.getCellHeight();
    long densityHash = 0xcbf29ce484222325L;
    for (int cx = 0; cx < size; cx++) {
      for (int cz = 0; cz < size; cz++) {
        for (int y = c.minY + ch / 2; y < c.minY + c.height; y += ch) {
          for (int z = cz * 16 + cw / 2; z < (cz + 1) * 16; z += cw) {
            for (int x = cx * 16 + cw / 2; x < (cx + 1) * 16; x += cw) {
              double v = finalDensity.compute(new DensityFunction.SinglePointContext(x, y, z));
              densityHash ^= Double.doubleToLongBits(v);
              densityHash *= 0x100000001b3L;
            }
          }
        }
      }
    }

    long combined = blockHash ^ (densityHash * 0x100000001b3L);
    return String.format("%016x/%016x/%016x", blockHash, densityHash, combined);
  }

  private static void printNodes(Ctx c, long seed) {
    var router = c.randomState.router();
    Map<String, DensityFunction> fields = new java.util.LinkedHashMap<>();
    fields.put("barrierNoise", router.barrierNoise());
    fields.put("fluidLevelFloodednessNoise", router.fluidLevelFloodednessNoise());
    fields.put("fluidLevelSpreadNoise", router.fluidLevelSpreadNoise());
    fields.put("lavaNoise", router.lavaNoise());
    fields.put("temperature", router.temperature());
    fields.put("vegetation", router.vegetation());
    fields.put("continents", router.continents());
    fields.put("erosion", router.erosion());
    fields.put("depth", router.depth());
    fields.put("ridges", router.ridges());
    fields.put("initialDensityWithoutJaggedness", router.initialDensityWithoutJaggedness());
    fields.put("finalDensity", router.finalDensity());
    fields.put("veinToggle", router.veinToggle());
    fields.put("veinRidged", router.veinRidged());
    fields.put("veinGap", router.veinGap());

    Map<String, Integer> totalByType = new TreeMap<>();
    IdentityHashMap<DensityFunction, Boolean> distinct = new IdentityHashMap<>();
    int totalOccurrences = 0;
    System.out.printf("density nodes seed=%d (structure is seed-independent; wiring is not)%n", seed);
    for (Map.Entry<String, DensityFunction> e : fields.entrySet()) {
      Map<String, Integer> byType = new TreeMap<>();
      int[] count = {0};
      e.getValue().mapAll(fn -> {
        String name = fn.getClass().getSimpleName();
        byType.merge(name, 1, Integer::sum);
        totalByType.merge(name, 1, Integer::sum);
        distinct.put(fn, Boolean.TRUE);
        count[0]++;
        return fn;
      });
      totalOccurrences += count[0];
      System.out.printf("%s: %d nodes%n", e.getKey(), count[0]);
    }
    System.out.println("type counts (occurrences across all router fields):");
    totalByType.entrySet().stream()
        .sorted(Map.Entry.<String, Integer>comparingByValue(Comparator.reverseOrder()).thenComparing(Map.Entry.comparingByKey()))
        .forEach(en -> System.out.printf("  %-28s %d%n", en.getKey(), en.getValue()));
    System.out.printf("total occurrences=%d distinct=%d types=%d%n", totalOccurrences, distinct.size(), totalByType.size());
  }
}
