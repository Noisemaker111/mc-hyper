// The game's own ChunkSerializer.write (a chunk made into the tags that are saved) over every chunk of a real saved region: read by the game's own ChunkSerializer.read into
// chunks of a level that has the game's own registries, block and biome containers, light, height maps, structures and ticks. See "Adding a family" in agent/README.md.
import java.io.*;
import java.nio.file.Path;
import java.security.*;
import java.util.*;
import net.minecraft.core.*;
import net.minecraft.nbt.*;
import net.minecraft.resources.RegistryDataLoader;
import net.minecraft.server.*;
import net.minecraft.server.dedicated.DedicatedServer;
import net.minecraft.server.level.*;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.packs.resources.*;
import net.minecraft.world.entity.ai.village.poi.PoiManager;
import net.minecraft.world.level.*;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.level.chunk.storage.*;
import net.minecraft.world.level.chunk.status.ChunkType;
import net.minecraft.world.level.dimension.DimensionType;
import net.minecraft.world.level.levelgen.structure.templatesystem.StructureTemplateManager;
import net.minecraft.world.level.lighting.*;
import net.minecraft.world.level.storage.*;

public class SaveFamily {
  static final int LAPS = Integer.getInteger("laps", 40);

  static class Host extends DedicatedServer {
    RegistryAccess.Frozen access;
    ResourceManager packs;
    StructureTemplateManager shapes;
    Host() { super(null, null, null, null, null, null, null, null); } // never run: allocated without it
    @Override public RegistryAccess.Frozen registryAccess() { return access; }
    @Override public ResourceManager getResourceManager() { return packs; }
    @Override public StructureTemplateManager getStructureManager() { return shapes; }
  }

  /** The game's light engine, asked on this thread. */
  static class Light extends ThreadedLevelLightEngine {
    LevelLightEngine real;
    Light() { super(null, null, false, null, null); }
    @Override public LayerLightEventListener getLayerListener(LightLayer l) { return real.getLayerListener(l); }
    @Override public void queueSectionData(LightLayer l, SectionPos p, DataLayer d) { real.queueSectionData(l, p, d); }
    @Override public void retainData(ChunkPos p, boolean on) { real.retainData(p, on); }
    @Override public int getMinLightSection() { return real.getMinLightSection(); }
    @Override public int getMaxLightSection() { return real.getMaxLightSection(); }
  }

  static class Source extends ServerChunkCache {
    Light light;
    Source() { super(null, null, null, null, null, null, 0, 0, false, null, null, null); }
    @Override public ThreadedLevelLightEngine getLightEngine() { return light; }
  }

  static class Points extends PoiManager {
    Points() { super(null, null, null, false, null, null, null); }
    @Override public void checkConsistencyWithBlocks(SectionPos p, LevelChunkSection s) { }
  }

  static class Land extends ServerLevel {
    Host host;
    Source source;
    DimensionType kind;
    LevelData data;
    Land() { super(null, null, null, null, null, null, null, false, 0, null, false, null); }
    @Override public MinecraftServer getServer() { return host; }
    @Override public RegistryAccess registryAccess() { return host.access; }
    @Override public ServerChunkCache getChunkSource() { return source; }
    @Override public DimensionType dimensionType() { return kind; }
    @Override public LevelData getLevelData() { return data; }
    @Override public long getGameTime() { return data.getGameTime(); }
    @Override public long getSeed() { return 8675309L; }
    @Override public int getHeight() { return kind.height(); }
    @Override public int getMinBuildHeight() { return kind.minY(); }
    @Override public ServerLevel getLevel() { return this; }
  }

  static Land land() throws Exception {
    MovementFamily.boot();
    if (Block.BLOCK_STATE_REGISTRY.size() == 0) // NeoForge numbers the states when a mod loader starts; none runs here
      for (Block b : net.minecraft.core.registries.BuiltInRegistries.BLOCK) for (BlockState s : b.getStateDefinition().getPossibleStates()) Block.BLOCK_STATE_REGISTRY.add(s);
    Land l = TrackingFamily.blank(Land.class);
    l.host = TrackingFamily.blank(Host.class);
    l.host.packs = new MultiPackResourceManager(PackType.SERVER_DATA, List.of(ServerPacksSource.createVanillaPackSource()));
    LayeredRegistryAccess<RegistryLayer> layers = RegistryLayer.createRegistryAccess();
    l.host.access = layers.replaceFrom(RegistryLayer.WORLDGEN, RegistryDataLoader.load(l.host.packs, layers.getAccessForLoading(RegistryLayer.WORLDGEN), RegistryDataLoader.WORLDGEN_REGISTRIES)).compositeAccess();
    Path none = java.nio.file.Files.createTempDirectory("save-bench"); // where a world would keep structures of its own
    try (var world = LevelStorageSource.createDefault(none).createAccess("none")) {
      l.host.shapes = new StructureTemplateManager(l.host.packs, world, net.minecraft.util.datafix.DataFixers.getDataFixer(), net.minecraft.core.registries.BuiltInRegistries.BLOCK.asLookup());
    }
    try (var all = java.nio.file.Files.walk(none)) { for (Path f : all.sorted(Comparator.reverseOrder()).toList()) java.nio.file.Files.delete(f); }
    l.kind = l.host.access.registryOrThrow(net.minecraft.core.registries.Registries.DIMENSION_TYPE).getOrThrow(net.minecraft.world.level.dimension.BuiltinDimensionTypes.OVERWORLD);
    PrimaryLevelData d = TrackingFamily.blank(PrimaryLevelData.class);
    d.setGameTime(123456);
    l.data = d;
    l.source = TrackingFamily.blank(Source.class);
    l.source.light = TrackingFamily.blank(Light.class);
    l.source.light.real = new LevelLightEngine(new LightChunkGetter() {
      public LightChunk getChunkForLighting(int x, int z) { return null; }
      public BlockGetter getLevel() { return l; }
    }, true, true);
    return l;
  }

  static byte[] bytes(CompoundTag t) throws IOException {
    ByteArrayOutputStream b = new ByteArrayOutputStream(1 << 16);
    NbtIo.write(t, (DataOutput) new DataOutputStream(b));
    return b.toByteArray();
  }

  public static void main(String[] a) throws Throwable {
    Land l = land();
    Points points = TrackingFamily.blank(Points.class);
    Path region = Path.of(a[1]);
    RegionStorageInfo info = new RegionStorageInfo("bench", Level.OVERWORLD, "chunk");
    List<ChunkAccess> whole = new ArrayList<>(), begun = new ArrayList<>();
    Block[] many = net.minecraft.core.registries.BuiltInRegistries.BLOCK.stream().toArray(Block[]::new);
    Random r = new Random(7);
    try (RegionFile f = new RegionFile(info, region, region.getParent(), false)) {
      for (int i = 0; i < 1024; i++) try (DataInputStream in = f.getChunkDataInputStream(new ChunkPos(i & 31, i >> 5))) {
        if (in == null) continue;
        CompoundTag t = NbtIo.read(in);
        ProtoChunk p = ChunkSerializer.read(l, points, info, new ChunkPos(t.getInt("xPos"), t.getInt("zPos")), t);
        ChunkAccess c = p instanceof ImposterProtoChunk made ? made.getWrapped() : p;
        if (p.getPersistedStatus().getChunkType() == ChunkType.LEVELCHUNK) {
          if (whole.size() % 9 == 4) for (int n = 0; n < (whole.size() % 2 == 0 ? 40 : 900); n++) // a few built in, one section with more kinds than a palette holds
            c.getSection(6).getStates().set(r.nextInt(16), r.nextInt(16), r.nextInt(16), many[r.nextInt(many.length)].getStateDefinition().getPossibleStates().get(0));
          whole.add(c);
        } else begun.add(c);
      }
    }
    if (whole.size() < 20) throw new Error("only " + whole.size() + " whole chunks in " + region);
    for (var part : List.of(Map.entry("world-io-nbt.chunk-tags", whole), Map.entry("world-io-nbt.chunk-tags-begun", begun))) {
      Meter m = null;
      String first = null;
      for (int lap = 0; lap < LAPS; lap++) {
        if (lap <= LAPS / 2) m = new Meter();
        List<CompoundTag> got = new ArrayList<>(part.getValue().size());
        m.start();
        for (ChunkAccess c : part.getValue()) got.add(ChunkSerializer.write(l, c));
        m.stop();
        if (lap % 8 != 0 && lap != LAPS - 1) continue;
        MessageDigest d = MessageDigest.getInstance("SHA-256");
        for (CompoundTag t : got) d.update(bytes(t)); // the very bytes that are compressed into the region file, order of the tags and all
        for (CompoundTag t : got) for (Tag s : t.getList("sections", Tag.TAG_COMPOUND)) for (Tag k : ((CompoundTag) s).getCompound("block_states").getList("palette", Tag.TAG_COMPOUND)) {
          ((CompoundTag) k).getCompound("Properties").putString("spoiled", "yes"); // as a mod may, told of the save: no later save may show it
          ((CompoundTag) k).putString("Name", "spoiled");
        }
        String is = HexFormat.of().formatHex(d.digest(), 0, 12);
        if (first == null) first = is;
        else if (!first.equals(is)) first = "CHANGED-BETWEEN-LAPS";
      }
      m.print(part.getKey(), part.getValue().size(), first);
    }
    System.exit(0);
  }
}
