// The game's own noise generator filling real terrain: the vanilla 1.21.1 overworld router (the one the recorded pack uses). See FAMILIES in agent/README.md.
import java.lang.reflect.*;
import java.nio.ByteBuffer;
import java.security.MessageDigest;
import java.util.*;
import java.util.function.Predicate;
import net.minecraft.core.*;
import net.minecraft.core.registries.Registries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.world.level.*;
import net.minecraft.world.level.biome.*;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.level.levelgen.*;
import net.minecraft.world.level.levelgen.blending.Blender;
import net.minecraft.world.level.levelgen.structure.*;

public class TerrainFamily {
  static final int SIDE = 10;

  public static void main(String[] a) throws Exception {
    net.minecraft.SharedConstants.tryDetectVersion();
    net.minecraft.server.Bootstrap.bootStrap();
    HolderLookup.Provider reg = VanillaRegistries.createLookup();
    MappedRegistry<Biome> biomes = new MappedRegistry<>(Registries.BIOME, com.mojang.serialization.Lifecycle.stable());
    reg.lookupOrThrow(Registries.BIOME).listElements().forEach(h -> biomes.register(h.key(), h.value(), RegistrationInfo.BUILT_IN));
    StructureManager none = new StructureManager(null, null, null) {
      @Override public List<StructureStart> startsForStructure(ChunkPos p, Predicate<Structure> f) { return List.of(); }
    };
    BiomeSource source = new FixedBiomeSource(biomes.getHolderOrThrow(Biomes.PLAINS));
    Method fill = NoiseBasedChunkGenerator.class.getDeclaredMethod("doFill", Blender.class, StructureManager.class, RandomState.class, ChunkAccess.class, int.class, int.class);
    fill.setAccessible(true);
    for (var key : List.of(NoiseGeneratorSettings.OVERWORLD, NoiseGeneratorSettings.NETHER)) {
      var settings = reg.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(key);
      NoiseSettings n = settings.value().noiseSettings();
      LevelHeightAccessor height = LevelHeightAccessor.create(n.minY(), n.height());
      NoiseBasedChunkGenerator gen = new NoiseBasedChunkGenerator(source, settings);
      RandomState random = RandomState.create(reg.asGetterLookup(), key, 12345L);
      Meter t = new Meter();
      ChunkAccess[] made = new ChunkAccess[SIDE * SIDE];
      MessageDigest d = MessageDigest.getInstance("SHA-256");
      ByteBuffer b = ByteBuffer.allocate(16384);
      // each lap is a square of land nobody has seen, chunk next to chunk, as players find it
      for (int lap = 0; lap < 4; lap++) {
        for (int i = 0; i < made.length; i++) made[i] = new ProtoChunk(new ChunkPos(lap * 61 - 87 + i / SIDE, lap * -37 + 23 + i % SIDE), UpgradeData.EMPTY, height, biomes, null);
        t.start();
        for (ChunkAccess c : made) fill.invoke(gen, Blender.empty(), none, random, c, Math.floorDiv(n.minY(), n.getCellHeight()), Math.floorDiv(n.height(), n.getCellHeight()));
        t.stop();
        for (ChunkAccess c : made) {
          for (LevelChunkSection s : c.getSections()) {
            b.clear();
            for (int i = 0; i < 4096; i++) b.putInt(Block.getId(s.getBlockState(i & 15, i >> 8, i >> 4 & 15)));
            d.update(b.array());
            // the palette's order is what the chunk's file and packet carry
            var buf = new net.minecraft.network.FriendlyByteBuf(io.netty.buffer.Unpooled.buffer());
            s.getStates().write(buf);
            d.update((byte) (s.hasOnlyAir() ? 1 : 0));
            d.update(buf.array(), 0, buf.writerIndex());
          }
          for (var h : c.getHeightmaps()) for (long v : h.getValue().getRawData()) d.update(ByteBuffer.allocate(8).putLong(0, v).array());
          for (var l : c.getPostProcessing()) d.update((l == null ? "-" : l.toString()).getBytes());
        }
      }
      t.print("worldgen-chunks.terrain-" + key.location().getPath(), made.length, HexFormat.of().formatHex(d.digest()));
    }
  }
}
