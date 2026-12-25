// The game's own RegionFile and NbtIo loading and saving every chunk of a real region, several passes. See FAMILIES in agent/README.md.
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.nio.file.*;
import java.security.*;
import java.util.*;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.NbtIo;
import net.minecraft.resources.ResourceKey;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.chunk.storage.*;

public class StorageFamily {
  /** Enough chunks for a stable time; eight passes over them end well past the first 1,000 calls, which the drop-in checks one by one. */
  static final int CHUNKS = 320;

  static RegionFile open(Path f) throws Exception { return new RegionFile(new RegionStorageInfo("bench", null, "chunk"), f, f.getParent(), false); }

  /** Digest of every chunk's content, in order, as the game writes it uncompressed. */
  static String digest(Path f) throws Exception {
    MessageDigest d = MessageDigest.getInstance("SHA-256");
    try (RegionFile r = open(f); DataOutputStream o = new DataOutputStream(new DigestOutputStream(java.io.OutputStream.nullOutputStream(), d))) {
      for (int i = 0; i < CHUNKS; i++) try (DataInputStream in = r.getChunkDataInputStream(new ChunkPos(i & 31, i >> 5))) {
        o.writeInt(i);
        if (in != null) NbtIo.write(NbtIo.read(in), o);
      }
    }
    return HexFormat.of().formatHex(d.digest());
  }

  public static void main(String[] a) throws Exception {
    Path dir = Files.createTempDirectory("storage-bench"), f = dir.resolve("r.0.0.mca");
    Files.copy(Path.of(a[1]), f);
    String before = digest(f);
    Meter load = null, save = null;
    int chunks = 0;
    for (int pass = 0; pass < 8; pass++) {
      if (pass <= 4) { load = new Meter(); save = new Meter(); }
      try (RegionFile r = open(f)) {
        List<CompoundTag> tags = new ArrayList<>(); List<ChunkPos> at = new ArrayList<>();
        load.start();
        for (int i = 0; i < CHUNKS; i++) { ChunkPos p = new ChunkPos(i & 31, i >> 5); try (DataInputStream in = r.getChunkDataInputStream(p)) { if (in != null) { tags.add(NbtIo.read(in)); at.add(p); } } }
        load.stop();
        save.start();
        for (int i = 0; i < tags.size(); i++) try (DataOutputStream o = r.getChunkDataOutputStream(at.get(i))) { NbtIo.write(tags.get(i), o); }
        save.stop();
        chunks = tags.size();
      }
    }
    String after = digest(f);
    long bytes = Files.size(f);
    for (Path p : List.of(f, dir)) Files.delete(p);
    String content = before.equals(after) ? after : "CHANGED-BY-REWRITING";
    load.print("world-io-nbt.chunk-load", chunks, content);
    save.print("world-io-nbt.chunk-save", chunks, content);
  }
}
