// The game's own blends of sky and fog colour, and Sodium's, as a frame asks for them: a camera crosses the biomes of a saved region, some of which are replaced
// on the way as a server's packet does. See "Adding a family" in agent/README.md.
import com.mojang.serialization.Codec;
import java.io.DataInputStream;
import java.nio.file.Path;
import java.util.*;
import net.caffeinemc.mods.sodium.client.util.color.FastCubicSampler;
import net.minecraft.client.multiplayer.*;
import net.minecraft.core.*;
import net.minecraft.core.registries.Registries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.nbt.*;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.util.CubicSampler;
import net.minecraft.world.level.*;
import net.minecraft.world.level.biome.*;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.level.chunk.storage.*;
import net.minecraft.world.phys.Vec3;

public class SkyFamily {
  static final int FRAMES = 3000, LAPS = 14, SIDE = LightingFamily.SIDE;

  static class Sky extends ClientLevel {
    Sky() { super(null, null, null, null, 0, 0, null, null, false, 0); } // never run: allocated without it
    @Override public float getTimeOfDay(float f) { return 0.1f; }
    @Override public float getRainLevel(float f) { return 0; }
    @Override public float getThunderLevel(float f) { return 0; }
    @Override public int getSkyFlashTime() { return 0; }
    @Override public int getHeight() { return LightingFamily.HEIGHT; }
    @Override public int getMinBuildHeight() { return LightingFamily.MIN_Y; }
  }

  static LevelChunkSection[][] biomes(Path region) throws Exception {
    Map<ResourceLocation, Holder<Biome>> known = new TreeMap<>();
    VanillaRegistries.createLookup().lookupOrThrow(Registries.BIOME).listElements().forEach(b -> known.put(b.key().location(), b));
    List<Holder<Biome>> all = new ArrayList<>(known.values());
    IdMapper<Holder<Biome>> ids = new IdMapper<>();
    all.forEach(ids::add);
    // a mod's biome this bare game does not know stands for one of the game's own, always the same
    Codec<Holder<Biome>> named = ResourceLocation.CODEC.xmap(k -> known.containsKey(k) ? known.get(k) : all.get(Math.floorMod(k.toString().hashCode(), all.size())), b -> b.unwrapKey().get().location());
    Holder<Biome> plains = known.get(Biomes.PLAINS.location());
    Codec<PalettedContainerRO<Holder<Biome>>> codec = PalettedContainer.codecRO(ids, named, PalettedContainer.Strategy.SECTION_BIOMES, plains);
    LevelChunkSection[][] out = new LevelChunkSection[SIDE * SIDE][LightingFamily.HEIGHT >> 4];
    try (RegionFile r = new RegionFile(new RegionStorageInfo("bench", null, "chunk"), region, region.getParent(), false)) {
      for (int i = 0; i < out.length; i++) {
        for (int s = 0; s < out[i].length; s++) {
          out[i][s] = TrackingFamily.blank(LevelChunkSection.class);
          TrackingFamily.set(out[i][s], LevelChunkSection.class, "biomes", new PalettedContainer<>(ids, plains, PalettedContainer.Strategy.SECTION_BIOMES));
        }
        try (DataInputStream in = r.getChunkDataInputStream(new ChunkPos(i % SIDE, i / SIDE))) {
          if (in != null) for (Tag t : NbtIo.read(in).getList("sections", Tag.TAG_COMPOUND)) {
            CompoundTag c = (CompoundTag) t;
            int s = c.getByte("Y") - (LightingFamily.MIN_Y >> 4);
            if (s >= 0 && s < out[i].length && c.contains("biomes")) TrackingFamily.set(out[i][s], LevelChunkSection.class, "biomes", codec.parse(NbtOps.INSTANCE, c.getCompound("biomes")).getOrThrow());
          }
        }
      }
    }
    return out;
  }

  static long mix(long seen, Vec3 v) { return ((seen * 31 ^ Double.doubleToLongBits(v.x)) * 31 ^ Double.doubleToLongBits(v.y)) * 31 ^ Double.doubleToLongBits(v.z); }

  @SuppressWarnings("unchecked")
  public static void main(String[] a) throws Throwable {
    java.io.PrintStream out = System.out;
    MovementFamily.boot();
    LevelChunkSection[][] sections = biomes(Path.of(a[1]));
    Sky l = TrackingFamily.blank(Sky.class);
    // the client's own chunk store, around the middle of the region
    ClientChunkCache store = TrackingFamily.blank(ClientChunkCache.class);
    Class<?> rows = Class.forName("net.minecraft.client.multiplayer.ClientChunkCache$Storage");
    var make = rows.getDeclaredConstructor(ClientChunkCache.class, int.class);
    make.setAccessible(true);
    Object kept = make.newInstance(store, 12);
    TrackingFamily.setInt(kept, rows, "viewCenterX", SIDE / 2);
    TrackingFamily.setInt(kept, rows, "viewCenterZ", SIDE / 2);
    TrackingFamily.set(store, ClientChunkCache.class, "storage", kept);
    TrackingFamily.set(l, ClientLevel.class, "chunkSource", store);
    var index = rows.getDeclaredMethod("getIndex", int.class, int.class);
    index.setAccessible(true);
    var slots = rows.getDeclaredField("chunks");
    slots.setAccessible(true);
    for (int i = 0; i < sections.length; i++) {
      LevelChunk k = TrackingFamily.blank(LevelChunk.class);
      TrackingFamily.set(k, ChunkAccess.class, "chunkPos", new ChunkPos(i % SIDE, i / SIDE));
      ((java.util.concurrent.atomic.AtomicReferenceArray<Object>) slots.get(kept)).set((int) index.invoke(kept, i % SIDE, i / SIDE), k);
      TrackingFamily.set(k, ChunkAccess.class, "sections", sections[i]);
      TrackingFamily.set(k, ChunkAccess.class, "levelHeightAccessor", LightingFamily.HEIGHTS);
    }
    BiomeManager biomes = new BiomeManager(l, 7);
    TrackingFamily.set(l, Level.class, "biomeManager", biomes);
    java.lang.reflect.Field held = LevelChunkSection.class.getDeclaredField("biomes");
    held.setAccessible(true);
    Set<Object> met = new HashSet<>();
    for (String kind : new String[] { "game", "sodium" }) {
      Meter m = null;
      Set<String> digests = new HashSet<>();
      for (int lap = 0; lap < LAPS; lap++) {
        if (lap <= LAPS / 2) m = new Meter();
        long seen = 1;
        List<Object[]> undo = new ArrayList<>();
        m.start();
        for (int f = 0; f < FRAMES; f++) {
          double x = 24 + f * 0.047, z = 24 + f * 0.041, y = 70 + 12 * Math.sin(f * 0.004);
          Vec3 eye = new Vec3(x, y, z), at = eye.subtract(2, 2, 2).scale(0.25);
          float bright = 0.9f + (f % 7) * 0.01f;
          if (f % 400 == 399) { // the section around the camera gets a far one's biomes
            LevelChunkSection s = sections[((int) z >> 4) * SIDE + ((int) x >> 4)][((int) y + 64) >> 4];
            undo.add(new Object[] { s, held.get(s) });
            TrackingFamily.set(s, LevelChunkSection.class, "biomes", held.get(sections[(f * 7) % sections.length][8]));
          }
          // the recorded frame of ATM10 asks for the sky four times and for the fog, whose colour is made from the biome's and the light, three times
          for (int k = 0; k < 7; k++) {
            Vec3 v;
            if (kind.equals("game")) v = k < 4 ? l.getSkyColor(eye, 0.5f) : CubicSampler.gaussianSampleVec3(at, (bx, by, bz) -> Vec3.fromRGB24(biomes.getNoiseBiomeAtQuart(bx, by, bz).value().getFogColor()).multiply(bright, bright, bright));
            else v = k < 4 ? FastCubicSampler.sampleColor(at, (bx, by, bz) -> l.getNoiseBiome(bx, by, bz).value().getSkyColor(), java.util.function.Function.identity())
              : FastCubicSampler.sampleColor(at, (bx, by, bz) -> l.getBiomeManager().getNoiseBiomeAtQuart(bx, by, bz).value().getFogColor(), c -> c.multiply(bright, bright, bright));
            seen = mix(seen, v);
          }
          if (lap == 0) met.add(l.getNoiseBiome((int) x >> 2, (int) y >> 2, (int) z >> 2));
        }
        m.stop();
        Collections.reverse(undo);
        for (Object[] u : undo) TrackingFamily.set(u[0], LevelChunkSection.class, "biomes", u[1]);
        digests.add(Long.toHexString(seen));
      }
      System.setOut(out);
      m.print("client-frame.sky-colour-" + kind, FRAMES, digests.size() == 1 ? digests.iterator().next() : "CHANGED-BETWEEN-LAPS");
    }
    if (met.size() < 2) throw new Error("the camera met one biome only");
    System.err.println("biomes met: " + met.size());
    System.exit(0);
  }
}
