// Sodium's own meshing task on real chunks, light and biomes of a saved region with the game's own block models: what a worker does to make a section of the
// world drawable. Every byte it would hand to the graphics card is compared. Needs the classes a client saved as woven (dump=all). See agent/README.md.
import java.nio.ByteBuffer;
import java.nio.file.*;
import java.security.MessageDigest;
import java.util.*;
import java.util.concurrent.*;
import net.caffeinemc.mods.sodium.client.render.chunk.RenderSection;
import net.caffeinemc.mods.sodium.client.render.chunk.compile.*;
import net.caffeinemc.mods.sodium.client.render.chunk.compile.tasks.ChunkBuilderMeshingTask;
import net.caffeinemc.mods.sodium.client.render.chunk.data.*;
import net.caffeinemc.mods.sodium.client.render.chunk.terrain.*;
import net.caffeinemc.mods.sodium.client.render.chunk.translucent_sorting.SortBehavior;
import net.caffeinemc.mods.sodium.client.render.chunk.vertex.format.ChunkMeshFormats;
import net.caffeinemc.mods.sodium.client.util.task.CancellationToken;
import net.caffeinemc.mods.sodium.client.world.LevelSlice;
import net.caffeinemc.mods.sodium.client.world.cloned.*;
import net.minecraft.client.*;
import net.minecraft.client.color.block.BlockColors;
import net.minecraft.client.multiplayer.ClientLevel;
import net.minecraft.client.renderer.DimensionSpecialEffects;
import net.minecraft.client.renderer.texture.*;
import net.minecraft.client.resources.model.*;
import net.minecraft.core.*;
import net.minecraft.network.chat.Component;
import net.minecraft.server.packs.*;
import net.minecraft.server.packs.repository.PackSource;
import net.minecraft.server.packs.resources.*;
import net.minecraft.util.profiling.*;
import net.minecraft.world.level.*;
import net.minecraft.world.level.biome.BiomeManager;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.level.dimension.DimensionType;
import net.minecraft.world.level.lighting.LevelLightEngine;
import org.joml.Vector3d;

public class MeshFamily {
  static final int LAPS = 10, FROM = 3, TO = 8;

  static class Land extends ClientLevel {
    LevelChunk[] chunks;
    LevelLightEngine light;
    DimensionType kind;
    Land() { super(null, null, null, null, 0, 0, null, null, false, 0); } // never run: allocated without it
    @Override public LevelChunk getChunk(int x, int z) { return chunks[z * LightingFamily.SIDE + x]; }
    @Override public LevelLightEngine getLightEngine() { return light; }
    RegistryAccess known;
    @Override public RegistryAccess registryAccess() { return known; }
    @Override public DimensionType dimensionType() { return kind; }
    @Override public int getHeight() { return LightingFamily.HEIGHT; }
    @Override public int getMinBuildHeight() { return LightingFamily.MIN_Y; }
  }

  static class Unseen extends TextureManager {
    Unseen() { super(null); }
    @Override public void register(net.minecraft.resources.ResourceLocation at, AbstractTexture t) {}
  }

  static java.lang.reflect.Method method(Class<?> c, String name) {
    for (var m : c.getDeclaredMethods()) if (m.getName().equals(name)) { m.setAccessible(true); return m; }
    throw new Error("no " + name + " in " + c);
  }

  static Object get(Object of, Class<?> c, String field) throws Exception { var f = c.getDeclaredField(field); f.setAccessible(true); return f.get(of); }

  static void setStatic(Class<?> c, String field, Object v) throws Exception {
    var f = c.getDeclaredField(field);
    if (f.getType() == int.class) TrackingFamily.U.putInt(TrackingFamily.U.staticFieldBase(f), TrackingFamily.U.staticFieldOffset(f), (Integer) v);
    else TrackingFamily.U.putObject(TrackingFamily.U.staticFieldBase(f), TrackingFamily.U.staticFieldOffset(f), v);
  }

  /** The game's models baked from its own files, as its model manager does at start; only the upload of the pictures is left out. */
  @SuppressWarnings("unchecked")
  static ModelManager models(BlockColors colors, Path assets) throws Exception {
    PackLocationInfo info = new PackLocationInfo("vanilla", Component.literal("vanilla"), PackSource.BUILT_IN, Optional.empty());
    ResourceManager files = new MultiPackResourceManager(PackType.CLIENT_RESOURCES, List.of(new FilePackResources.FileResourcesSupplier(assets).openPrimary(info)));
    com.mojang.blaze3d.systems.RenderSystem.initRenderThread();
    setStatic(com.mojang.blaze3d.systems.RenderSystem.class, "MAX_SUPPORTED_TEXTURE_SIZE", 16384);
    ModelManager m = new ModelManager(new Unseen(), colors, 4);
    net.neoforged.neoforge.client.model.geometry.GeometryLoaderManager.init();
    Executor pool = ForkJoinPool.commonPool();
    ProfilerFiller quiet = InactiveProfiler.INSTANCE;
    var blocks = ((CompletableFuture<Map<net.minecraft.resources.ResourceLocation, net.minecraft.client.renderer.block.model.BlockModel>>) method(ModelManager.class, "loadBlockModels").invoke(null, files, pool)).join();
    var states = ((CompletableFuture<Map<net.minecraft.resources.ResourceLocation, List<BlockStateModelLoader.LoadedJson>>>) method(ModelManager.class, "loadBlockStates").invoke(null, files, pool)).join();
    ModelBakery bakery = new ModelBakery(colors, quiet, blocks, states);
    Map<net.minecraft.resources.ResourceLocation, AtlasSet.StitchResult> pictures = new HashMap<>();
    ((AtlasSet) get(m, ModelManager.class, "atlases")).scheduleLoad(files, 4, pool).forEach((k, v) -> pictures.put(k, v.join()));
    Object made = method(ModelManager.class, "loadModels").invoke(m, quiet, pictures, bakery);
    for (AtlasSet.StitchResult r : pictures.values()) {
      TextureAtlas atlas = (TextureAtlas) get(r, AtlasSet.StitchResult.class, "atlas");
      SpriteLoader.Preparations p = (SpriteLoader.Preparations) get(r, AtlasSet.StitchResult.class, "preparations");
      TrackingFamily.set(atlas, TextureAtlas.class, "texturesByName", Map.copyOf(p.regions()));
      TrackingFamily.set(atlas, TextureAtlas.class, "missingSprite", p.regions().get(MissingTextureAtlasSprite.getLocation()));
    }
    TrackingFamily.set(m, ModelManager.class, "missingModel", get(made, made.getClass(), "missingModel"));
    TrackingFamily.set(m, ModelManager.class, "modelBakery", bakery);
    TrackingFamily.set(m, ModelManager.class, "bakedRegistry", bakery.getBakedTopLevelModels());
    m.getBlockModelShaper().replaceCache((Map<net.minecraft.world.level.block.state.BlockState, BakedModel>) get(made, made.getClass(), "modelCache"));
    return m;
  }

  static <T> T make(Class<T> c, Object... with) throws Exception {
    for (var k : c.getDeclaredConstructors()) if (k.getParameterCount() == with.length) { k.setAccessible(true); return c.cast(k.newInstance(with)); }
    throw new Error("no such constructor of " + c);
  }

  /** NeoForge's kinds of fluid and what they look like, registered by its own handlers as at start: Sodium asks for the colour of water through them. */
  static void fluids() throws Exception {
    var kinds = net.neoforged.neoforge.registries.NeoForgeRegistries.FLUID_TYPES;
    var fresh = make(net.neoforged.neoforge.registries.NewRegistryEvent.class);
    fresh.register(kinds);
    method(fresh.getClass(), "fill").invoke(fresh);
    var into = make(net.neoforged.neoforge.registries.RegisterEvent.class, kinds.key(), kinds);
    Object list = get(null, net.neoforged.neoforge.common.NeoForgeMod.class, "VANILLA_FLUID_TYPES");
    method(net.neoforged.neoforge.registries.DeferredRegister.class, "addEntries").invoke(list, into);
    method(net.neoforged.neoforge.client.ClientNeoForgeMod.class, "onRegisterClientExtensions").invoke(null, make(net.neoforged.neoforge.client.extensions.common.RegisterClientExtensionsEvent.class));
  }

  static void digest(MessageDigest d, ChunkBuildOutput o) {
    ByteBuffer n = ByteBuffer.allocate(8);
    d.update(n.clear().putLong(o.info.visibilityData ^ o.info.flags).array());
    if (o.info.animatedSprites != null) Arrays.stream(o.info.animatedSprites).map(s -> s.contents().name().toString()).sorted().forEach(s -> d.update(s.getBytes()));
    for (TerrainRenderPass p : DefaultTerrainRenderPasses.ALL) {
      BuiltSectionMeshParts m = o.getMesh(p);
      d.update((byte) (m == null ? 0 : 1));
      if (m == null) continue;
      for (int s : m.getVertexSegments()) d.update(n.clear().putLong(s).array());
      ByteBuffer b = m.getVertexData().getDirectBuffer().duplicate();
      b.clear();
      d.update(b);
    }
  }

  public static void main(String[] a) throws Throwable {
    java.io.PrintStream out = System.out;
    MovementFamily.boot();
    // the client's side of NeoForge tells every mod about colours and models: there are none
    net.neoforged.fml.ModList none = net.neoforged.fml.ModList.of(List.of(), List.of());
    method(net.neoforged.fml.ModList.class, "setLoadedMods").invoke(none, List.of());
    fluids();
    Path assets;
    try (var all = Files.walk(Path.of(a[0]))) { assets = all.filter(p -> p.getFileName().toString().matches("client-.*-extra\\.jar")).findFirst().orElseThrow(); }
    Minecraft mc = TrackingFamily.blank(Minecraft.class);
    setStatic(Minecraft.class, "instance", mc);
    BlockColors colors = BlockColors.createDefault();
    TrackingFamily.set(mc, Minecraft.class, "blockColors", colors);
    TrackingFamily.set(mc, Minecraft.class, "modelManager", models(colors, assets));
    net.neoforged.neoforge.client.textures.FluidSpriteCache.reload();
    Options options = TrackingFamily.blank(Options.class);
    Map.of("biomeBlendRadius", 2, "ambientOcclusion", true, "graphicsMode", GraphicsStatus.FANCY).forEach((name, value) -> {
      try {
        OptionInstance<?> o = TrackingFamily.blank(OptionInstance.class);
        TrackingFamily.set(o, OptionInstance.class, "value", value);
        TrackingFamily.set(options, Options.class, name, o);
      } catch (Exception e) { throw new Error(e); }
    });
    TrackingFamily.set(mc, Minecraft.class, "options", options);

    LightingFamily.World w = LightingFamily.load(Path.of(a[1]));
    LevelChunkSection[][] biomes = SkyFamily.biomes(Path.of(a[1]));
    Land l = TrackingFamily.blank(Land.class);
    l.light = LightingFamily.light(w, new Meter());
    l.kind = net.minecraft.data.registries.VanillaRegistries.createLookup().lookupOrThrow(net.minecraft.core.registries.Registries.DIMENSION_TYPE).getOrThrow(net.minecraft.world.level.dimension.BuiltinDimensionTypes.OVERWORLD).value();
    var kinds = new MappedRegistry<>(net.minecraft.core.registries.Registries.BIOME, com.mojang.serialization.Lifecycle.stable());
    net.minecraft.data.registries.VanillaRegistries.createLookup().lookupOrThrow(net.minecraft.core.registries.Registries.BIOME).listElements().forEach(b -> kinds.register(b.key(), b.value(), RegistrationInfo.BUILT_IN));
    l.known = new RegistryAccess.ImmutableRegistryAccess(List.of(kinds));
    TrackingFamily.set(l, ClientLevel.class, "effects", new DimensionSpecialEffects.OverworldEffects());
    TrackingFamily.set(l, ClientLevel.class, "modelDataManager", new net.neoforged.neoforge.client.model.data.ModelDataManager(l));
    TrackingFamily.set(l, Level.class, "biomeManager", new BiomeManager(l, 7));
    TrackingFamily.set(mc, Minecraft.class, "level", l);
    l.chunks = new LevelChunk[w.chunks.length];
    for (int i = 0; i < l.chunks.length; i++) {
      LevelChunk k = l.chunks[i] = TrackingFamily.blank(LevelChunk.class);
      LevelChunkSection[] s = w.chunks[i].getSections();
      for (int y = 0; y < s.length; y++) TrackingFamily.set(s[y], LevelChunkSection.class, "biomes", get(biomes[i][y], LevelChunkSection.class, "biomes"));
      TrackingFamily.set(k, ChunkAccess.class, "sections", s);
      TrackingFamily.set(k, ChunkAccess.class, "chunkPos", w.chunks[i].getPos());
      TrackingFamily.set(k, ChunkAccess.class, "levelHeightAccessor", LightingFamily.HEIGHTS);
      TrackingFamily.set(k, ChunkAccess.class, "blockEntities", new HashMap<>());
      TrackingFamily.set(k, LevelChunk.class, "level", l);
      TrackingFamily.set(k, LevelChunk.class, "auxLightManager", new net.neoforged.neoforge.common.world.LevelChunkAuxiliaryLightManager(k));
    }

    setStatic(net.caffeinemc.mods.sodium.client.SodiumClientMod.class, "OPTIONS", net.caffeinemc.mods.sodium.client.gui.SodiumOptions.defaults());
    ClonedChunkSectionCache copies = new ClonedChunkSectionCache(l);
    List<ChunkBuilderMeshingTask> tasks = new ArrayList<>();
    double eye = FROM * 16 + 40;
    for (int z = FROM; z < TO; z++) for (int x = FROM; x < TO; x++) for (int y = LightingFamily.MIN_Y >> 4; y < (LightingFamily.MIN_Y + LightingFamily.HEIGHT) >> 4; y++) {
      ChunkRenderContext c = y == LightingFamily.MIN_Y >> 4 ? null : LevelSlice.prepare(l, SectionPos.of(x, y, z), copies);
      if (c != null) tasks.add(new ChunkBuilderMeshingTask(new RenderSection(null, x, y, z), 0, new Vector3d(eye, 70, eye), c, SortBehavior.STATIC, false));
    }
    ChunkBuildContext with = new ChunkBuildContext(l, ChunkMeshFormats.COMPACT);
    CancellationToken never = new CancellationToken() {
      @Override public boolean isCancelled() { return false; }
      @Override public void setCancelled() {}
    };
    Meter m = null;
    Set<String> digests = new HashSet<>();
    long bytes = 0;
    for (int lap = 0; lap < LAPS; lap++) {
      if (lap <= LAPS / 2) m = new Meter();
      MessageDigest d = MessageDigest.getInstance("SHA-256");
      for (ChunkBuilderMeshingTask t : tasks) {
        if (t == tasks.get(0)) m.start0(true);
        else m.start();
        ChunkBuildOutput o = t.execute(with, never);
        m.pause();
        digest(d, o);
        if (lap == 0) for (BuiltSectionMeshParts p : o.meshes.values()) bytes += p.getVertexData().getLength();
        o.destroy();
      }
      m.stop0();
      digests.add(HexFormat.of().formatHex(d.digest()));
    }
    System.setOut(out);
    m.print("section-mesh.sodium", tasks.size(), digests.size() == 1 ? digests.iterator().next() : "CHANGED-BETWEEN-LAPS");
    System.err.println(tasks.size() + " sections, " + bytes / 1024 + " KB of vertices");
    if (bytes == 0) throw new Error("nothing was drawn");
    System.exit(0);
  }
}
