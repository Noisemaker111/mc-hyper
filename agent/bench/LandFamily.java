// Features of new land over real chunks of a saved region, in the game's own WorldGenRegion: "so many on every layer" picks its places, and the game's own ore, lichen and
// sculk features are placed there. Every place and every block afterwards is compared. See "Adding a family" in agent/README.md.
import java.nio.ByteBuffer;
import java.nio.file.Path;
import java.security.MessageDigest;
import java.util.*;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.atomic.*;
import java.util.stream.Collectors;
import net.minecraft.core.*;
import net.minecraft.data.worldgen.placement.PlacementUtils;
import net.minecraft.server.level.*;
import net.minecraft.util.*;
import net.minecraft.util.valueproviders.*;
import net.minecraft.world.level.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.level.chunk.status.*;
import net.minecraft.world.level.levelgen.*;
import net.minecraft.world.level.levelgen.feature.*;
import net.minecraft.world.level.levelgen.feature.configurations.*;
import net.minecraft.world.level.levelgen.placement.*;
import net.minecraft.world.level.levelgen.structure.templatesystem.BlockMatchTest;
import net.minecraft.world.ticks.ProtoChunkTicks;

public class LandFamily {
  static final int SIDE = LightingFamily.SIDE, LAPS = 24, OUT = 12; // chunks further out than the saved ones are asked for as holders, never looked at

  static class Land extends MovementFamily.Land {
    @Override public void onBlockStateChange(BlockPos p, BlockState was, BlockState is) {}
    @Override public net.minecraft.world.level.lighting.LevelLightEngine getLightEngine() { return null; }
  }

  static ChunkHolder holder(ChunkAccess c) {
    try {
      ChunkHolder h = TrackingFamily.blank(ChunkHolder.class);
      AtomicReferenceArray<Object> f = new AtomicReferenceArray<>(ChunkStatus.getStatusList().size());
      for (int i = 0; i < f.length(); i++) f.set(i, CompletableFuture.completedFuture(ChunkResult.of(c)));
      TrackingFamily.set(h, GenerationChunkHolder.class, "futures", f);
      return h;
    } catch (Exception e) { throw new Error(e); }
  }

  static WorldGenRegion region(Land l, StaticCache2D<GenerationChunkHolder> all, ChunkAccess center) throws Exception {
    WorldGenRegion r = TrackingFamily.blank(WorldGenRegion.class);
    TrackingFamily.set(r, WorldGenRegion.class, "cache", all);
    TrackingFamily.set(r, WorldGenRegion.class, "center", center);
    TrackingFamily.set(r, WorldGenRegion.class, "level", l);
    TrackingFamily.set(r, WorldGenRegion.class, "random", new LegacyRandomSource(center.getPos().toLong()));
    TrackingFamily.set(r, WorldGenRegion.class, "generatingStep", ChunkPyramid.GENERATION_PYRAMID.getStepTo(ChunkStatus.FEATURES));
    return r;
  }

  public static void main(String[] a) throws Throwable {
    Thread.setDefaultUncaughtExceptionHandler((t, e) -> { System.err.println("TOP " + e); for (int i = 0; i < 7; i++) System.err.println("TOP " + e.getStackTrace()[i]); System.exit(1); });
    Land l = MovementFamily.land(Land.class, Path.of(a[1]));
    ChunkAccess[] now = l.world.chunks, saved = now.clone();
    PlacementModifier[] rules = { CountOnEveryLayerPlacement.of(6), CountOnEveryLayerPlacement.of(UniformInt.of(1, 24)) };
    OreConfiguration ore = new OreConfiguration(new BlockMatchTest(Blocks.STONE), Blocks.GRANITE.defaultBlockState(), 48), deep = new OreConfiguration(new BlockMatchTest(Blocks.DEEPSLATE), Blocks.DEEPSLATE_IRON_ORE.defaultBlockState(), 9);
    MultifaceGrowthConfiguration lichen = new MultifaceGrowthConfiguration((MultifaceBlock) Blocks.GLOW_LICHEN, 20, false, true, true, 0.5F,
      HolderSet.direct(Block::builtInRegistryHolder, Blocks.STONE, Blocks.ANDESITE, Blocks.DIORITE, Blocks.GRANITE, Blocks.DIRT, Blocks.DEEPSLATE, Blocks.TUFF, Blocks.CALCITE));
    SculkPatchConfiguration sculk = new SculkPatchConfiguration(10, 32, 64, 0, 1, UniformInt.of(1, 3), 0.5F);
    PlacedFeature plant = new PlacedFeature(Holder.direct(new ConfiguredFeature<>(Feature.SIMPLE_BLOCK, new SimpleBlockConfiguration(net.minecraft.world.level.levelgen.feature.stateproviders.BlockStateProvider.simple(Blocks.DEAD_BUSH)))),
      List.of(BlockPredicateFilter.forPredicate(net.minecraft.world.level.levelgen.blockpredicates.BlockPredicate.ONLY_IN_AIR_PREDICATE)));
    PlacedFeature patch = new PlacedFeature(Holder.direct(new ConfiguredFeature<>(Feature.RANDOM_PATCH, new RandomPatchConfiguration(96, 7, 3, Holder.direct(plant)))),
      List.of(RarityFilter.onAverageOnceEvery(2), CountPlacement.of(UniformInt.of(1, 5)), InSquarePlacement.spread(), PlacementUtils.HEIGHTMAP));
    Meter[] m = null;
    Set<String> digests = new HashSet<>(), places = new HashSet<>();
    ChunkGenerator maker = TrackingFamily.blank(FlatLevelSource.class); // asked for its height only
    long[] placed = new long[5];
    int found = 0, regions = (SIDE - 2) * (SIDE - 2);
    for (int lap = 0; lap < LAPS; lap++) {
      if (lap <= LAPS / 2) m = new Meter[] { new Meter(), new Meter(), new Meter() };
      for (int i = 0; i < now.length; i++) {
        LevelChunkSection[] s = new LevelChunkSection[saved[i].getSections().length];
        for (int k = 0; k < s.length; k++) { s[k] = new LevelChunkSection(RoomFamily.again(saved[i].getSections()[k].getStates()), null); s[k].recalcBlockCounts(); }
        ProtoChunk c = new ProtoChunk(saved[i].getPos(), UpgradeData.EMPTY, s, new ProtoChunkTicks<>(), new ProtoChunkTicks<>(), LightingFamily.HEIGHTS, null, null);
        TrackingFamily.set(c, ProtoChunk.class, "status", ChunkStatus.CARVERS);
        now[i] = c;
      }
      StaticCache2D<GenerationChunkHolder> all = StaticCache2D.create(SIDE / 2, SIDE / 2, SIDE / 2 + OUT, (x, z) -> { ChunkAccess c = l.world.at(x, z); return holder(c == null ? now[0] : c); });
      MessageDigest d = MessageDigest.getInstance("SHA-256");
      ByteBuffer b = ByteBuffer.allocate(8);
      for (int part = 0; part < 3; part++) for (int cz = 1; cz < SIDE - 1; cz++) for (int cx = 1; cx < SIDE - 1; cx++) {
        WorldGenRegion r = region(l, all, now[cz * SIDE + cx]);
        BlockPos corner = new BlockPos(cx * 16, 0, cz * 16);
        RandomSource random = new LegacyRandomSource(cz * 31 + cx);
        if (part == 0) {
          PlacementContext in = new PlacementContext(r, maker, Optional.empty());
          for (PlacementModifier rule : rules) {
            m[0].start0(cx == 1 && cz == 1 && rule == rules[0]);
            List<BlockPos> at = rule.getPositions(in, random, corner).collect(Collectors.toList());
            m[0].pause();
            found += at.size();
            for (BlockPos p : at) d.update(b.clear().putLong(p.asLong()).array());
          }
          d.update(b.clear().putLong(random.nextLong()).array()); // the same draws
          continue;
        }
        if (part == 2) {
          m[2].start0(cx == 1 && cz == 1);
          for (int i = 0; i < 4; i++) if (patch.place(r, maker, random, corner)) placed[4]++;
          m[2].pause();
          d.update(b.clear().putLong(random.nextLong()).array());
          continue;
        }
        m[1].start0(cx == 1 && cz == 1);
        for (int i = 0; i < 28; i++) {
          BlockPos p = corner.offset(random.nextInt(16), i % 7 == 6 ? -50 + random.nextInt(50) : -60 + random.nextInt(130), random.nextInt(16));
          int kind = i % 7 == 6 ? 3 : i % 7 >= 4 ? 2 : i % 2;
          boolean did = kind == 0 ? Feature.ORE.place(ore, r, maker, random, p) : kind == 1 ? Feature.ORE.place(deep, r, maker, random, p)
            : kind == 2 ? Feature.MULTIFACE_GROWTH.place(lichen, r, maker, random, p) : Feature.SCULK_PATCH.place(sculk, r, maker, random, p);
          if (did) placed[kind]++;
        }
        m[1].pause();
        d.update(b.clear().putLong(random.nextLong()).array());
      }
      m[0].stop0();
      m[1].stop0();
      m[2].stop0();
      for (ChunkAccess c : now) for (LevelChunkSection s : c.getSections()) for (int i = 0; i < 4096; i++) d.update(b.clear().putLong(Block.getId(s.getBlockState(i & 15, i >> 8, i >> 4 & 15))).array());
      digests.add(HexFormat.of().formatHex(d.digest()));
    }
    System.err.println(found / LAPS + " places a lap; placed a lap: ore " + placed[0] / LAPS + ", deep ore " + placed[1] / LAPS + ", lichen " + placed[2] / LAPS + ", sculk " + placed[3] / LAPS + ", patches " + placed[4] / LAPS);
    String all = digests.size() == 1 ? digests.iterator().next() : "CHANGED-BETWEEN-LAPS";
    m[0].print("worldgen-chunks.ground-layers", regions, all);
    m[1].print("worldgen-chunks.land-reads", regions, all);
    m[2].print("worldgen-chunks.placement-walk", regions, all);
    System.exit(0);
  }
}
