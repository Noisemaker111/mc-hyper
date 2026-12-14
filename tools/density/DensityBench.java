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
// --compiled runs the same fill a second time per repeat on a RandomState whose router
// CompiledFill replaced, and throws unless every repeat's block hash equals stock's
// (fill_repeat / fill_median / fill_checksum / compiled_fill_stats lines). It also checks
// the other users of a NoiseChunk against stock (fill_consumers: base heights and
// columns, the climate sampler, the aquifer at single points), a non-NoiseChunk visitor
// (fill_foreign_walk) and a chunk with a non-empty Blender (fill_blended), then runs the
// older point evaluator's self-check and timing. -Dmchyper.fill=ab|compiled|stock picks
// the sides run in this JVM (default ab); -Dmchyper.fill.nopoints=true skips the point
// evaluator. Design: docs/density.md, "The compiled fill".
//
// --nodes prints the router's density-function node types and counts instead of timing.
// --dump <file> additionally writes the first timed repeat's noise fill (the compiled
// fill's under --compiled) to <file>: one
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
import net.minecraft.world.level.NoiseColumn;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.levelgen.Aquifer;
import net.minecraft.world.level.levelgen.DensityFunction;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseChunk;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.NoiseRouter;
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
    RandomState compiledState;      // same seed, router replaced by CompiledFill (--compiled)
    CompiledFill.Stats fillStats;
  }

  public static void main(String[] args) throws Exception {
    long seed = 12345L;
    int size = 32; // chunks per axis: size*size chunks, same square as tools/chunks.ts
    int repeats = 5;
    int warmup = 3;
    boolean nodes = false;
    String dump = null;
    boolean compiled = false;
    for (int i = 0; i < args.length; i++) {
      switch (args[i]) {
        case "--nodes" -> nodes = true;
        case "--compiled" -> compiled = true;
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

    // --compiled: the full fill with the compiled router (CompiledFill), interleaved with the
    // stock fill in this JVM. -Dmchyper.fill=compiled|stock runs one side only (a JVM whose
    // JIT never saw the other side); the default "ab" runs stock then compiled per repeat.
    String fillMode = compiled ? System.getProperty("mchyper.fill", "ab") : "stock";
    if (!fillMode.equals("ab") && !fillMode.equals("compiled") && !fillMode.equals("stock"))
      throw new IllegalArgumentException("mchyper.fill must be ab, compiled or stock");
    boolean runStock = !fillMode.equals("compiled"), runCompiledFill = !fillMode.equals("stock");
    if (runCompiledFill) {
      c.compiledState = RandomState.create(c.registries.asGetterLookup(), NoiseGeneratorSettings.OVERWORLD, seed);
      c.fillStats = CompiledFill.install(c.compiledState);
      foreignWalkCheck(c);   // before any NoiseChunk exists: the first visitor the router meets is not one
    }

    // Warm-up passes run the identical fill so JIT/GC settle before the timed repeats.
    // They are not checksummed: the timed repeats verify bit-exactness between themselves.
    for (int w = 0; w < warmup; w++) {
      if (runStock) fillPass(c, size, c.randomState);
      if (runCompiledFill) fillPass(c, size, c.compiledState);
      System.out.printf("warmup %d: done loadavg=%s%n", w + 1, loadavg());
    }

    // Full checksum (blocks + density) on the first timed repeat; block-only after that
    // (blocks already encode the density outcome, and single-point density sampling is
    // the expensive part). All repeats, stock and compiled, must agree on the block hash.
    double[] nsPerChunk = new double[repeats];
    double[] compiledNs = new double[repeats];
    // Thread CPU time per chunk beside the wall time: on a shared box it moves less with other
    // load than wall time does (still not evidence; the quiet-machine job's wall time is).
    double[] stockCpu = new double[repeats], compiledCpu = new double[repeats];
    java.lang.management.ThreadMXBean tmx = java.lang.management.ManagementFactory.getThreadMXBean();
    String checksum = null;
    String blockChecksum = null;
    String postChecksum = null;     // fluid-update marks (the aquifer's flag): stock and compiled must agree
    ChunkAccess[] dumpPass = null;
    ChunkAccess[] lastStock = null, lastCompiled = null;   // every 16th chunk of the last repeat (consumersCheck)
    for (int r = 0; r < repeats; r++) {
      String line = "";
      if (runStock) {
        ChunkAccess[] pass = new ChunkAccess[chunks];
        long cpu0 = tmx.getCurrentThreadCpuTime();
        long t0 = System.nanoTime();
        fillInto(c, size, pass, c.randomState);
        long ns = System.nanoTime() - t0;
        stockCpu[r] = (double) (tmx.getCurrentThreadCpuTime() - cpu0) / chunks;
        if (r == 0 && !runCompiledFill) dumpPass = pass;
        if (r == repeats - 1) lastStock = everySixteenth(pass);
        nsPerChunk[r] = (double) ns / chunks;
        String sum = checksum(c, pass, size, checksum == null);
        String blocks = sum.split("/")[0];
        if (blockChecksum == null) { blockChecksum = blocks; checksum = sum; }
        else if (!blockChecksum.equals(blocks)) throw new AssertionError("checksum changed between repeats: " + blockChecksum + " vs " + blocks);
        String post = postChecksum(pass);
        if (postChecksum == null) postChecksum = post;
        else if (!postChecksum.equals(post)) throw new AssertionError("fluid-update marks changed between repeats: " + postChecksum + " vs " + post);
        System.out.printf("repeat %d: %.1f ns/chunk (total %.3f s) checksum=%s loadavg=%s%n", r + 1, nsPerChunk[r], ns / 1e9, sum, loadavg());
      }
      if (runCompiledFill) {
        ChunkAccess[] pass = new ChunkAccess[chunks];
        long cpu0 = tmx.getCurrentThreadCpuTime();
        long t0 = System.nanoTime();
        fillInto(c, size, pass, c.compiledState);
        long ns = System.nanoTime() - t0;
        compiledCpu[r] = (double) (tmx.getCurrentThreadCpuTime() - cpu0) / chunks;
        if (r == 0) dumpPass = pass;
        if (r == repeats - 1) lastCompiled = everySixteenth(pass);
        compiledNs[r] = (double) ns / chunks;
        String sum = checksum(c, pass, size, checksum == null);
        String blocks = sum.split("/")[0];
        if (blockChecksum == null) { blockChecksum = blocks; checksum = sum; }
        else if (!blockChecksum.equals(blocks))
          throw new AssertionError("compiled fill block checksum differs: expected " + blockChecksum + " got " + blocks + " (repeat " + (r + 1) + ")");
        String post = postChecksum(pass);
        if (postChecksum == null) postChecksum = post;
        else if (!postChecksum.equals(post))
          throw new AssertionError("compiled fill fluid-update marks differ: expected " + postChecksum + " got " + post + " (repeat " + (r + 1) + ")");
        System.out.printf("fill_repeat %d: compiled=%.1f ns/chunk%s blocks=%s match=true loadavg=%s%n", r + 1, compiledNs[r],
            runStock ? String.format(" stock=%.1f ns/chunk speedup=%.3fx", nsPerChunk[r], nsPerChunk[r] / compiledNs[r]) : "", blocks, loadavg());
      }
    }

    if (!runCompiledFill && postChecksum != null) System.out.println("fill_postprocess stock=" + postChecksum);
    if (runStock) {
      double[] sorted = nsPerChunk.clone();
      Arrays.sort(sorted);
      double median = sorted[sorted.length / 2];
      System.out.printf("median_ns_per_chunk=%.1f spread_ns_per_chunk=[%.1f, %.1f] min=%.1f max=%.1f loadavg=%s%n",
          median, sorted[0], sorted[sorted.length - 1], sorted[0], sorted[sorted.length - 1], loadavg());
      System.out.printf("repeats_ns_per_chunk=%s%n", joinDoubles(nsPerChunk));
    }
    if (runCompiledFill) {
      double cMed = median(compiledNs);
      System.out.printf("fill_median compiled=%.1f spread_compiled=[%.1f, %.1f]%s%n", cMed, min(compiledNs), max(compiledNs),
          runStock ? String.format(" stock=%.1f spread_stock=[%.1f, %.1f] speedup=%.3f", median(nsPerChunk), min(nsPerChunk), max(nsPerChunk), median(nsPerChunk) / cMed) : "");
      System.out.printf("fill_repeats_ns_per_chunk compiled=%s%n", joinDoubles(compiledNs));
      System.out.printf("fill_cpu_median compiled=%.1f%s (thread CPU ns/chunk)%n", median(compiledCpu),
          runStock ? String.format(" stock=%.1f speedup=%.3f", median(stockCpu), median(stockCpu) / median(compiledCpu)) : "");
      if (runStock) {
        consumersCheck(c, size, lastStock, lastCompiled);
        blendedCheck(c);
      }
      aquiferFailClosedCheck(c);
      // every repeat above already threw unless its block hash equals this one
      System.out.printf("fill_checksum mode=%s blocks=%s all_repeats_match=true postprocess=%s%n", fillMode, blockChecksum, postChecksum);
      System.out.println("compiled_fill_stats " + c.fillStats);
      if (CompiledAquifer.COUNT) {
        System.out.println("compiled_aquifer_paths " + CompiledAquifer.counts());
        if (runStock) {   // fluid statuses each side computed over the same chunks (every 16th of the last repeat)
          long ns = 0, nc = 0;
          for (int i = 0; i < lastStock.length; i++) {
            ns += CompiledAquifer.statusCount(lastStock[i].getOrCreateNoiseChunk(ch -> { throw new IllegalStateException(); }).aquifer());
            nc += CompiledAquifer.statusCount(lastCompiled[i].getOrCreateNoiseChunk(ch -> { throw new IllegalStateException(); }).aquifer());
          }
          System.out.printf("compiled_aquifer_statuses chunks=%d stock=%d compiled=%d%n", lastStock.length, ns, nc);
        }
      }
      if (c.fillStats.sessions.sum() == 0 || c.fillStats.cellsFast.sum() == 0)
        throw new AssertionError("compiled fill did not run compiled (see compiled_fill_stats): the block hash above is stock's own");
      if (!CompiledAquifer.OFF && c.fillStats.aquifers.sum() == 0)
        throw new AssertionError("no NoiseChunk got the compiled aquifer (see compiled_fill_stats aquifer_stock_why)");
    }
    System.out.println("checksum=" + checksum);
    // Outside every timed section (like the checksum): the dump is the first timed
    // repeat's fill (the compiled fill's under --compiled), whose block hash the repeats verified.
    if (dump != null) writeDump(dumpPass, Path.of(dump));
    if (compiled && !Boolean.getBoolean("mchyper.fill.nopoints")) runCompiled(c, size, repeats, checksum);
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

  /** --compiled: compile finalDensity's point graph (CompiledRouter), prove it bit-identical
   *  to stock compute() on the checksum grid plus a deterministic random point set, then time
   *  stock vs compiled compute() interleaved over the same per-chunk corner points NoiseChunk
   *  evaluates (cell corners: (16/cellWidth + 1)^2 x (height/cellHeight + 1) per chunk).
   *  The stock doFill median above stays the context number; the ratio here is same-work. */
  private static void runCompiled(Ctx c, int size, int repeats, String stockChecksum) throws Exception {
    DensityFunction stockFn = c.randomState.router().finalDensity();
    long ct0 = System.nanoTime();
    CompiledRouter.Result r = CompiledRouter.compile(stockFn);
    long compileMs = (System.nanoTime() - ct0) / 1_000_000;
    System.out.printf("compiled_stats compile_ms=%d distinct=%d compiled=%d pruned=%d called_through=%d instrs=%d segments=%d temps=%d prunes_range=%d prunes_minmax=%d prunes_clamp=%d%n",
        compileMs, r.distinctReachable, r.nodesCompiled, r.nodesPruned, r.nodesCalledThrough, r.instructions, r.segments, r.temps,
        r.prunesRange, r.prunesMinMax, r.prunesClamp);
    System.out.println("compiled_kinds=" + r.byKind);
    System.out.println("compiled_called_through_types=" + r.calledThroughTypes);
    DensityFunction fn = r.fn;

    // Bit-exactness: checksum grid (identical loops to checksum()) ...
    int cw = c.noiseSettings.getCellWidth();
    int ch = c.noiseSettings.getCellHeight();
    long stockDensityHash = 0xcbf29ce484222325L;
    long compiledDensityHash = 0xcbf29ce484222325L;
    for (int cx = 0; cx < size; cx++) {
      for (int cz = 0; cz < size; cz++) {
        for (int y = c.minY + ch / 2; y < c.minY + c.height; y += ch) {
          for (int z = cz * 16 + cw / 2; z < (cz + 1) * 16; z += cw) {
            for (int x = cx * 16 + cw / 2; x < (cx + 1) * 16; x += cw) {
              var ctx = new DensityFunction.SinglePointContext(x, y, z);
              double sv = stockFn.compute(ctx);
              double cv = fn.compute(ctx);
              if (Double.doubleToLongBits(sv) != Double.doubleToLongBits(cv))
                throw new AssertionError("compiled mismatch on checksum grid at (" + x + "," + y + "," + z + "): stock=" + sv + " compiled=" + cv);
              stockDensityHash ^= Double.doubleToLongBits(sv); stockDensityHash *= 0x100000001b3L;
              compiledDensityHash ^= Double.doubleToLongBits(cv); compiledDensityHash *= 0x100000001b3L;
            }
          }
        }
      }
    }
    String stockDensityPart = stockChecksum.split("/")[1];
    String compiledDensityPart = String.format("%016x", compiledDensityHash);
    System.out.printf("compiled_density_hash=%s stock_density_hash=%s match=%s%n",
        compiledDensityPart, stockDensityPart, compiledDensityPart.equals(stockDensityPart));
    if (!compiledDensityPart.equals(stockDensityPart))
      throw new AssertionError("compiled density hash != stock density hash");

    // ... plus a deterministic pseudo-random point set well outside the checksum grid.
    long rng = 0x9E3779B97F4A7C15L;
    for (int i = 0; i < 20000; i++) {
      rng = rng * 6364136223846793005L + 1442695040888963407L;
      int x = (int) ((rng >>> 33) % 8192) - 4096;
      rng = rng * 6364136223846793005L + 1442695040888963407L;
      int y = (int) ((rng >>> 33) % 640) - 128;
      rng = rng * 6364136223846793005L + 1442695040888963407L;
      int z = (int) ((rng >>> 33) % 8192) - 4096;
      var ctx = new DensityFunction.SinglePointContext(x, y, z);
      double sv = stockFn.compute(ctx);
      double cv = fn.compute(ctx);
      if (Double.doubleToLongBits(sv) != Double.doubleToLongBits(cv)) {
        String where = findMismatch(stockFn, ctx, new java.util.IdentityHashMap<>());
        throw new AssertionError("compiled mismatch at random point (" + x + "," + y + "," + z + "): stock=" + sv + " compiled=" + cv + " first bad node: " + where);
      }
    }
    System.out.println("compiled_selfcheck=pass (checksum grid + 20000 random points, bit-identical)");

    // Pruning mechanism proof on a synthetic graph whose bounds are provable: yClampedGradient
    // in [-1,1]; min(grad,-5) is always -5, rangeChoice(grad,2,3,7,9) always takes the
    // out-of-range side (9), clamp(grad,2,3) always saturates (2). The vanilla graph above
    // has no provable instances under stock bounds (pruned=0 there is the honest count).
    {
      var grad = net.minecraft.world.level.levelgen.DensityFunctions.yClampedGradient(-64, 320, -1.0, 1.0);
      var synth = net.minecraft.world.level.levelgen.DensityFunctions.add(
          net.minecraft.world.level.levelgen.DensityFunctions.add(
              net.minecraft.world.level.levelgen.DensityFunctions.min(grad, net.minecraft.world.level.levelgen.DensityFunctions.constant(-5.0)),
              net.minecraft.world.level.levelgen.DensityFunctions.rangeChoice(grad, 2.0, 3.0,
                  net.minecraft.world.level.levelgen.DensityFunctions.constant(7.0), net.minecraft.world.level.levelgen.DensityFunctions.constant(9.0))),
          grad.clamp(2.0, 3.0));
      CompiledRouter.Result sr = CompiledRouter.compile(synth);
      long r2 = 0x123456789L;
      for (int i = 0; i < 2000; i++) {
        r2 = r2 * 6364136223846793005L + 1442695040888963407L;
        int x = (int) ((r2 >>> 33) % 8192) - 4096;
        r2 = r2 * 6364136223846793005L + 1442695040888963407L;
        int y = (int) ((r2 >>> 33) % 640) - 128;
        var ctx = new DensityFunction.SinglePointContext(x, y, x * 3 + y);
        double sv = synth.compute(ctx), cv = sr.fn.compute(ctx);
        if (Double.doubleToLongBits(sv) != Double.doubleToLongBits(cv))
          throw new AssertionError("synthetic prune-test mismatch at (" + x + "," + y + "): stock=" + sv + " compiled=" + cv);
      }
      System.out.printf("compiled_prune_test range=%d minmax=%d clamp=%d match=true%n", sr.prunesRange, sr.prunesMinMax, sr.prunesClamp);
      if (sr.prunesRange < 1 || sr.prunesMinMax < 1 || sr.prunesClamp < 1)
        throw new AssertionError("synthetic prune test: expected all three prune kinds to fire");
    }

    // Timing over the chunk corner points, stock and compiled interleaved per repeat.
    int chunks = size * size;
    int nx = 16 / cw + 1, ny = c.noiseSettings.height() / ch + 1;
    int perChunk = nx * nx * ny;
    int[] px = new int[chunks * perChunk];
    int[] py = new int[chunks * perChunk];
    int[] pz = new int[chunks * perChunk];
    int idx = 0;
    for (int cx = 0; cx < size; cx++) for (int cz = 0; cz < size; cz++)
      for (int iy = 0; iy < ny; iy++) for (int iz = 0; iz < nx; iz++) for (int ix = 0; ix < nx; ix++) {
        px[idx] = cx * 16 + ix * cw; py[idx] = c.minY + iy * ch; pz[idx] = cz * 16 + iz * cw; idx++;
      }
    long sink = 0;
    // one warm-up pass each (untimed; JIT + generated-class verification already ran above)
    for (int i = 0; i < px.length; i++) sink = sink * 0x100000001b3L ^ Double.doubleToLongBits(fn.compute(new DensityFunction.SinglePointContext(px[i], py[i], pz[i])));
    for (int i = 0; i < px.length; i++) sink = sink * 0x100000001b3L ^ Double.doubleToLongBits(stockFn.compute(new DensityFunction.SinglePointContext(px[i], py[i], pz[i])));
    double[] stockNs = new double[repeats], compNs = new double[repeats];
    for (int rep = 0; rep < repeats; rep++) {
      long t0 = System.nanoTime();
      for (int i = 0; i < px.length; i++) sink = sink * 0x100000001b3L ^ Double.doubleToLongBits(stockFn.compute(new DensityFunction.SinglePointContext(px[i], py[i], pz[i])));
      long sNs = System.nanoTime() - t0;
      t0 = System.nanoTime();
      for (int i = 0; i < px.length; i++) sink = sink * 0x100000001b3L ^ Double.doubleToLongBits(fn.compute(new DensityFunction.SinglePointContext(px[i], py[i], pz[i])));
      long cNs = System.nanoTime() - t0;
      stockNs[rep] = (double) sNs / chunks;
      compNs[rep] = (double) cNs / chunks;
      System.out.printf("compiled_repeat %d: stock_points=%.1f ns/chunk compiled_points=%.1f ns/chunk speedup=%.3fx points_per_chunk=%d sink=%016x loadavg=%s%n",
          rep + 1, stockNs[rep], compNs[rep], stockNs[rep] / compNs[rep], perChunk, sink, loadavg());
    }
    double sMed = median(stockNs), cMed = median(compNs);
    System.out.printf("compiled_median stock_points=%.1f compiled_points=%.1f speedup=%.3f spread_compiled=[%.1f, %.1f] sink=%016x%n",
        sMed, cMed, sMed / cMed, min(compNs), max(compNs), sink);
  }

  /** Diagnostic walk: smallest subtree whose compiled value differs from stock at ctx. */
  private static String findMismatch(DensityFunction n, DensityFunction.FunctionContext ctx,
                                       Map<DensityFunction, DensityFunction> compiledCache) {
    DensityFunction cf = compiledCache.computeIfAbsent(n, k -> CompiledRouter.compile(k).fn);
    double sv = n.compute(ctx), cv = cf.compute(ctx);
    String self = n.getClass().getSimpleName() + " kind=" + CompiledRouter.debugKind(n) + " stock=" + sv + " compiled=" + cv;
    if (Double.doubleToLongBits(sv) == Double.doubleToLongBits(cv)) return null;
    for (DensityFunction child : CompiledRouter.debugChildren(n)) {
      String sub = findMismatch(child, ctx, compiledCache);
      if (sub != null) return self + " -> " + sub;
    }
    return self + " (children agree; this node's own emission is wrong) components=" + describe(n);
  }

  private static String describe(Object n) {
    if (!n.getClass().isRecord()) return n.getClass().getName();
    StringBuilder sb = new StringBuilder();
    for (var rc : n.getClass().getRecordComponents()) {
      try {
        var acc = rc.getAccessor(); acc.setAccessible(true);
        Object v = acc.invoke(n);
        sb.append(rc.getName()).append('=').append(v == null ? "null" : v.getClass().getSimpleName() + ":" + v).append(' ');
      } catch (Exception e) { sb.append(rc.getName()).append("=<err> "); }
    }
    return sb.toString();
  }

  private static double median(double[] xs) {
    double[] s = xs.clone(); Arrays.sort(s); return s[s.length / 2];
  }
  private static double min(double[] xs) { double m = xs[0]; for (double v : xs) m = Math.min(m, v); return m; }
  private static double max(double[] xs) { double m = xs[0]; for (double v : xs) m = Math.max(m, v); return m; }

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

  private static ChunkAccess[] fillPass(Ctx c, int size, RandomState state) throws Exception {
    ChunkAccess[] pass = new ChunkAccess[size * size];
    fillInto(c, size, pass, state);
    return pass;
  }

  /** Stock doFill for chunk (x, z) in 0..size-1, mirroring fillFromNoise's cell-row maths
   *  (firstCellY, cellCountY) so the reflective call is the exact fill a server performs. */
  private static void fillInto(Ctx c, int size, ChunkAccess[] pass, RandomState state) throws Exception {
    fillInto(c, size, pass, state, Blender.empty());
  }

  private static void fillInto(Ctx c, int size, ChunkAccess[] pass, RandomState state, Blender blender) throws Exception {
    int firstCellY = Math.floorDiv(c.noiseSettings.minY(), c.noiseSettings.getCellHeight());
    int cellCountY = Math.floorDiv(c.noiseSettings.height(), c.noiseSettings.getCellHeight());
    LevelHeightAccessor heightAccessor = LevelHeightAccessor.create(c.minY, c.height);
    int i = 0;
    for (int x = 0; x < size; x++) {
      for (int z = 0; z < size; z++) {
        ProtoChunk chunk = new ProtoChunk(new ChunkPos(x, z), UpgradeData.EMPTY, heightAccessor, c.biomeRegistry, null);
        try {
          c.doFill.invoke(c.generator, blender, c.structures, state, chunk, firstCellY, cellCountY);
        } catch (InvocationTargetException e) {
          if (e.getCause() instanceof Exception ex) throw ex;
          throw e;
        }
        pass[i++] = chunk;
      }
    }
  }

  private static ChunkAccess[] everySixteenth(ChunkAccess[] pass) {
    ChunkAccess[] out = new ChunkAccess[(pass.length + 15) / 16];
    for (int i = 0; i < out.length; i++) out[i] = pass[i * 16];
    return out;
  }

  /** A visitor that is not a NoiseChunk's (a mod walking the router, RandomState's own
   *  wiring pass) must be handed the stock graph. Its first walk may meet one marker per
   *  router field that stock does not have (how the visitor's kind is learnt); every later
   *  walk by that visitor class must be node for node the stock walk. */
  private static void foreignWalkCheck(Ctx c) {
    int fields = NoiseRouter.class.getRecordComponents().length;
    int stock = countWalk(c.randomState.router());
    int first = countWalk(c.compiledState.router()), again = countWalk(c.compiledState.router());
    System.out.printf("fill_foreign_walk stock_nodes=%d compiled_first=%d compiled_again=%d%n", stock, first, again);
    if (again != stock || first < stock || first > stock + fields)
      throw new AssertionError("a non-NoiseChunk visitor did not get the stock graph from the compiled router");
  }

  private static int countWalk(NoiseRouter router) {
    int[] n = new int[1];
    router.mapAll(new DensityFunction.Visitor() {
      @Override public DensityFunction apply(DensityFunction f) { n[0]++; return f; }
    });
    return n[0];
  }

  /** The other users of a NoiseChunk built from the compiled router, against stock: base
   *  heights and columns (structure placement; a one-cell NoiseChunk per call), the cached
   *  climate sampler (biomes), and the aquifer asked at single points (carvers). */
  private static void consumersCheck(Ctx c, int size, ChunkAccess[] stock, ChunkAccess[] comp) throws Exception {
    LevelHeightAccessor level = LevelHeightAccessor.create(c.minY, c.height);
    java.util.Random rnd = new java.util.Random(0x5eedL);
    int span = size * 16, heights = 0, columns = 0, climate = 0, substance = 0;
    Heightmap.Types[] types = {Heightmap.Types.WORLD_SURFACE_WG, Heightmap.Types.OCEAN_FLOOR_WG};
    for (int i = 0; i < 768; i++) {
      // a third inside the filled square, the rest up to 30,000 blocks out, negative coordinates included
      int x = i % 3 == 0 ? rnd.nextInt(span) : rnd.nextInt(60001) - 30000;
      int z = i % 3 == 0 ? rnd.nextInt(span) : rnd.nextInt(60001) - 30000;
      for (Heightmap.Types t : types) {
        int a = c.generator.getBaseHeight(x, z, t, level, c.randomState), b = c.generator.getBaseHeight(x, z, t, level, c.compiledState);
        if (a != b) throw new AssertionError("getBaseHeight differs at " + x + "," + z + " " + t + ": stock " + a + " compiled " + b);
        heights++;
      }
      NoiseColumn ca = c.generator.getBaseColumn(x, z, level, c.randomState), cb = c.generator.getBaseColumn(x, z, level, c.compiledState);
      for (int y = c.minY; y < c.minY + c.height; y++)
        if (ca.getBlock(y) != cb.getBlock(y)) throw new AssertionError("getBaseColumn differs at " + x + "," + y + "," + z);
      columns++;
    }
    Method sampler = NoiseChunk.class.getDeclaredMethod("cachedClimateSampler", NoiseRouter.class, List.class);
    sampler.setAccessible(true);
    for (int i = 0; i < stock.length; i++) {
      NoiseChunk na = stock[i].getOrCreateNoiseChunk(ch -> { throw new IllegalStateException("the fill left no NoiseChunk"); });
      NoiseChunk nb = comp[i].getOrCreateNoiseChunk(ch -> { throw new IllegalStateException("the fill left no NoiseChunk"); });
      if (!stock[i].getPos().equals(comp[i].getPos())) throw new AssertionError("chunk samples out of step");
      int bx = stock[i].getPos().getMinBlockX(), bz = stock[i].getPos().getMinBlockZ();
      Climate.Sampler sa = (Climate.Sampler) sampler.invoke(na, c.randomState.router(), c.settings.spawnTarget());
      Climate.Sampler sb = (Climate.Sampler) sampler.invoke(nb, c.compiledState.router(), c.settings.spawnTarget());
      for (int qy = c.minY >> 2; qy < (c.minY + c.height) >> 2; qy++) {
        for (int dz = 0; dz < 4; dz++) {
          for (int dx = 0; dx < 4; dx++) {
            int qx = (bx >> 2) + dx, qz = (bz >> 2) + dz;
            if (!sa.sample(qx, qy, qz).equals(sb.sample(qx, qy, qz)))
              throw new AssertionError("climate sample differs at quart " + qx + "," + qy + "," + qz);
            climate++;
          }
        }
      }
      Aquifer aa = na.aquifer(), ab = nb.aquifer();
      for (int k = 0; k < 256; k++) {
        DensityFunction.SinglePointContext p =
            new DensityFunction.SinglePointContext(bx + rnd.nextInt(16), c.minY + rnd.nextInt(c.height), bz + rnd.nextInt(16));
        BlockState ba = aa.computeSubstance(p, 0.0), bb = ab.computeSubstance(p, 0.0);
        if (ba != bb || aa.shouldScheduleFluidUpdate() != ab.shouldScheduleFluidUpdate())
          throw new AssertionError("aquifer substance differs at " + p.blockX() + "," + p.blockY() + "," + p.blockZ());
        substance++;
      }
    }
    System.out.printf("fill_consumers heights=%d columns=%d climate=%d substance=%d match=true%n", heights, columns, climate, substance);
  }

  /** A NoiseChunk that blends old terrain must get the stock mapping. A Blender that is
   *  not the empty singleton but holds no old chunks makes NoiseChunk take that path while
   *  blending nothing, so both sides must produce the plain fill's blocks. */
  private static void blendedCheck(Ctx c) throws Exception {
    var ctor = Blender.class.getDeclaredConstructor(it.unimi.dsi.fastutil.longs.Long2ObjectOpenHashMap.class,
        it.unimi.dsi.fastutil.longs.Long2ObjectOpenHashMap.class);
    ctor.setAccessible(true);
    Blender blender = (Blender) ctor.newInstance(new it.unimi.dsi.fastutil.longs.Long2ObjectOpenHashMap<>(),
        new it.unimi.dsi.fastutil.longs.Long2ObjectOpenHashMap<>());
    int size = 3;
    ChunkAccess[] plain = new ChunkAccess[size * size], a = new ChunkAccess[size * size], b = new ChunkAccess[size * size];
    fillInto(c, size, plain, c.randomState);
    long before = c.fillStats.stockSessions.sum(), compiledBefore = c.fillStats.sessions.sum();
    fillInto(c, size, a, c.randomState, blender);
    fillInto(c, size, b, c.compiledState, blender);
    String want = checksum(c, plain, size, false), sa = checksum(c, a, size, false), sb = checksum(c, b, size, false);
    long stockSessions = c.fillStats.stockSessions.sum() - before, compiledSessions = c.fillStats.sessions.sum() - compiledBefore;
    if (!sa.equals(want) || !sb.equals(want)) throw new AssertionError("blended fill differs: plain " + want + " stock " + sa + " compiled " + sb);
    if (stockSessions != size * size || compiledSessions != 0)
      throw new AssertionError("a NoiseChunk with a non-empty Blender was not mapped stock: stock_sessions=" + stockSessions + " compiled_sessions=" + compiledSessions);
    System.out.printf("fill_blended chunks=%d blocks=%s stock_sessions=%d compiled_sessions=%d match=true%n",
        size * size, sb.split("/")[0], stockSessions, compiledSessions);
  }

  /** FNV-1a over every chunk's post-processing marks (doFill marks fluid blocks for an update
   *  when the aquifer's shouldScheduleFluidUpdate says so): section index, then each packed position. */
  private static String postChecksum(ChunkAccess[] pass) {
    long h = 0xcbf29ce484222325L;
    for (ChunkAccess chunk : pass) {
      it.unimi.dsi.fastutil.shorts.ShortList[] lists = chunk.getPostProcessing();
      for (int i = 0; i < lists.length; i++) {
        if (lists[i] == null) continue;
        h ^= i; h *= 0x100000001b3L;
        for (int k = 0; k < lists[i].size(); k++) { h ^= lists[i].getShort(k) & 0xffffL; h *= 0x100000001b3L; }
      }
      h ^= 0xff; h *= 0x100000001b3L;
    }
    return String.format("%016x", h);
  }

  /** Where the compiled aquifer must not run, it does not: (1) a generator whose settings turn
   *  aquifers off hands NoiseChunk the disabled aquifer, a class of another shape, so every
   *  chunk keeps it (and blocks equal stock's for those settings); (2) the stock aquifer class
   *  with one constant changed, as a mixin or another version would change it, does not hash
   *  to the shape the compiled aquifer reimplements. */
  private static void aquiferFailClosedCheck(Ctx c) throws Exception {
    NoiseGeneratorSettings s = c.settings;
    NoiseGeneratorSettings dry = new NoiseGeneratorSettings(s.noiseSettings(), s.defaultBlock(), s.defaultFluid(), s.noiseRouter(),
        s.surfaceRule(), s.spawnTarget(), s.seaLevel(), s.disableMobGeneration(), false, s.oreVeinsEnabled(), s.useLegacyRandomSource());
    NoiseBasedChunkGenerator gen = new NoiseBasedChunkGenerator(c.generator.getBiomeSource(), Holder.direct(dry));
    NoiseBasedChunkGenerator saved = c.generator;
    int size = 2;
    ChunkAccess[] a = new ChunkAccess[size * size], b = new ChunkAccess[size * size];
    long stockBefore = c.fillStats.aquiferStock.sum(), compiledBefore = c.fillStats.aquifers.sum();
    try {
      c.generator = gen;
      fillInto(c, size, a, c.randomState);
      fillInto(c, size, b, c.compiledState);
    } finally { c.generator = saved; }
    String sa = checksum(c, a, size, false), sb = checksum(c, b, size, false);
    long stockAq = c.fillStats.aquiferStock.sum() - stockBefore, compiledAq = c.fillStats.aquifers.sum() - compiledBefore;
    if (!sa.equals(sb)) throw new AssertionError("aquifers-off fill differs: stock " + sa + " compiled " + sb);
    if (!CompiledAquifer.OFF && (stockAq != size * size || compiledAq != 0))
      throw new AssertionError("the disabled aquifer was replaced: aquifer_stock=" + stockAq + " aquifers=" + compiledAq);

    Class<?> cls = Class.forName("net.minecraft.world.level.levelgen.Aquifer$NoiseBasedAquifer");
    byte[] bytes = CompiledAquifer.classBytes(cls);
    String real = CompiledAquifer.fingerprint(bytes, cls.getClassLoader());
    org.objectweb.asm.ClassWriter cw = new org.objectweb.asm.ClassWriter(0);
    boolean[] changed = {false};
    new org.objectweb.asm.ClassReader(bytes).accept(new org.objectweb.asm.ClassVisitor(org.objectweb.asm.Opcodes.ASM9, cw) {
      @Override public org.objectweb.asm.MethodVisitor visitMethod(int acc, String n, String d, String sig, String[] ex) {
        return new org.objectweb.asm.MethodVisitor(org.objectweb.asm.Opcodes.ASM9, super.visitMethod(acc, n, d, sig, ex)) {
          @Override public void visitLdcInsn(Object v) {   // the similarity divisor 25.0 -> 24.0
            if (!changed[0] && v instanceof Double dv && dv == 25.0) { changed[0] = true; v = 24.0; }
            super.visitLdcInsn(v);
          }
        };
      }
    }, 0);
    String patched = CompiledAquifer.fingerprint(cw.toByteArray(), cls.getClassLoader());
    if (!changed[0] || patched.equals(CompiledAquifer.EXPECTED) || !real.equals(CompiledAquifer.EXPECTED))
      throw new AssertionError("aquifer fingerprint: stock " + real + " patched " + patched + " expected " + CompiledAquifer.EXPECTED);
    System.out.printf("fill_aquifer_failclosed aquifers_off_chunks=%d blocks=%s match=true aquifer_stock=%d aquifers=%d stock_class=%s patched_class=%s patched_accepted=false%n",
        size * size, sb.split("/")[0], stockAq, compiledAq, real, patched);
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
