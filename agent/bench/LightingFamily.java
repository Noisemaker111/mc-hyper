// The game's own LevelLightEngine lighting real chunks of a saved region from nothing, chunk by chunk, as the server does at generation. See FAMILIES in agent/README.md.
import java.io.DataInputStream;
import java.nio.ByteBuffer;
import java.nio.file.*;
import java.security.*;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.SectionPos;
import net.minecraft.nbt.*;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.*;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.level.chunk.storage.*;
import net.minecraft.world.level.lighting.LevelLightEngine;
import net.minecraft.world.level.material.FluidState;
import net.minecraft.world.ticks.ProtoChunkTicks;

public class LightingFamily {
  static final int SIDE = 12, MIN_Y = -64, HEIGHT = 384;
  static final LevelHeightAccessor HEIGHTS = LevelHeightAccessor.create(MIN_Y, HEIGHT);

  static final class World implements LightChunkGetter, BlockGetter {
    final ChunkAccess[] chunks = new ChunkAccess[SIDE * SIDE];
    final List<Long> updated = new ArrayList<>();
    ChunkAccess at(int x, int z) { return x < 0 || z < 0 || x >= SIDE || z >= SIDE ? null : chunks[z * SIDE + x]; }
    public LightChunk getChunkForLighting(int x, int z) { return at(x, z); }
    public BlockGetter getLevel() { return this; }
    public void onLightUpdate(LightLayer layer, SectionPos pos) { updated.add(pos.asLong() * 2 + layer.ordinal()); }
    public int getHeight() { return HEIGHT; }
    public int getMinBuildHeight() { return MIN_Y; }
    public BlockEntity getBlockEntity(BlockPos p) { return null; }
    public BlockState getBlockState(BlockPos p) { ChunkAccess c = at(p.getX() >> 4, p.getZ() >> 4); return c == null ? Blocks.AIR.defaultBlockState() : c.getBlockState(p); }
    public FluidState getFluidState(BlockPos p) { return getBlockState(p).getFluidState(); }
  }

  static World load(Path region) throws Exception {
    World w = new World();
    var codec = PalettedContainer.codecRW(Block.BLOCK_STATE_REGISTRY, BlockState.CODEC, PalettedContainer.Strategy.SECTION_STATES, Blocks.AIR.defaultBlockState());
    try (RegionFile r = new RegionFile(new RegionStorageInfo("bench", null, "chunk"), region, region.getParent(), false)) {
      for (int z = 0; z < SIDE; z++) for (int x = 0; x < SIDE; x++) {
        LevelChunkSection[] sections = new LevelChunkSection[HEIGHT >> 4];
        try (DataInputStream in = r.getChunkDataInputStream(new ChunkPos(x, z))) {
          if (in != null) for (Tag t : NbtIo.read(in).getList("sections", Tag.TAG_COMPOUND)) {
            CompoundTag s = (CompoundTag) t;
            int i = s.getByte("Y") - (MIN_Y >> 4);
            // a mod block this bare game does not know reads as the codec's partial result
            if (i >= 0 && i < sections.length && s.contains("block_states")) sections[i] = new LevelChunkSection(codec.parse(NbtOps.INSTANCE, s.getCompound("block_states")).promotePartial(e -> {}).getOrThrow(), null);
          }
        }
        for (int i = 0; i < sections.length; i++) if (sections[i] == null) sections[i] = new LevelChunkSection(new PalettedContainer<>(Block.BLOCK_STATE_REGISTRY, Blocks.AIR.defaultBlockState(), PalettedContainer.Strategy.SECTION_STATES), null);
        ChunkAccess c = new ProtoChunk(new ChunkPos(x, z), UpgradeData.EMPTY, sections, new ProtoChunkTicks<>(), new ProtoChunkTicks<>(), HEIGHTS, null, null);
        c.initializeLightSources();
        w.chunks[z * SIDE + x] = c;
      }
    }
    return w;
  }

  /** Lights every chunk; only the engine's own calls are timed. */
  static LevelLightEngine light(World w, Meter m) {
    w.updated.clear();
    LevelLightEngine e = new LevelLightEngine(w, true, true);
    m.start();
    for (ChunkAccess c : w.chunks) {
      LevelChunkSection[] s = c.getSections();
      for (int i = 0; i < s.length; i++) if (!s[i].hasOnlyAir()) e.updateSectionStatus(SectionPos.of(c.getPos(), (MIN_Y >> 4) + i), false);
    }
    e.runLightUpdates();
    for (ChunkAccess c : w.chunks) {
      e.setLightEnabled(c.getPos(), true);
      e.propagateLightSources(c.getPos());
      e.runLightUpdates();
    }
    m.stop();
    return e;
  }

  /** Every light nibble the game would see, of both layers, and every section it was told changed. */
  static String digest(World w, LevelLightEngine e) throws Exception {
    MessageDigest d = MessageDigest.getInstance("SHA-256");
    ByteBuffer n = ByteBuffer.allocate(8);
    for (LightLayer layer : LightLayer.values()) for (ChunkAccess c : w.chunks) for (int y = e.getMinLightSection(); y < e.getMaxLightSection(); y++) {
      DataLayer l = e.getLayerListener(layer).getDataLayerData(SectionPos.of(c.getPos(), y));
      if (l == null) d.update((byte) 0);
      else {
        d.update((byte) (l.isEmpty() ? 1 : l.isDefinitelyHomogenous() ? 2 : 3));
        d.update(l.copy().getData());
      }
    }
    Collections.sort(w.updated);
    for (long u : w.updated) d.update(n.clear().putLong(u).array());
    return HexFormat.of().formatHex(d.digest());
  }

  public static void main(String[] a) throws Exception {
    java.io.PrintStream out = System.out; // Bootstrap replaces it with the game's logger
    SharedConstants.tryDetectVersion();
    Bootstrap.bootStrap();
    World w = load(Path.of(a[1]));
    Meter m = null;
    Set<String> digests = new HashSet<>();
    for (int pass = 0; pass < 12; pass++) {
      if (pass <= 6) m = new Meter();
      LevelLightEngine e = light(w, m);
      if (pass == 0 || pass == 11) digests.add(digest(w, e));
    }
    System.setOut(out);
    m.print("lighting.chunk", w.chunks.length, digests.size() == 1 ? digests.iterator().next() : "CHANGED-BETWEEN-PASSES");
  }
}
