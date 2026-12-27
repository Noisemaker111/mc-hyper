// The game's own packing of chunk sections for a save (PalettedContainer.pack), over every section of real saved chunks, some with blocks changed since they
// were loaded. See "Adding a family" in agent/README.md.
import java.util.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.*;

public class PackFamily {
  static final int LAPS = 24;

  public static void main(String[] a) throws Throwable {
    MovementFamily.Land l = MovementFamily.land(MovementFamily.Land.class, java.nio.file.Path.of(a[1]));
    if (Block.BLOCK_STATE_REGISTRY.size() == 0) // NeoForge numbers the states when a mod loader starts; none runs here
      for (Block b : net.minecraft.core.registries.BuiltInRegistries.BLOCK) for (BlockState s : b.getStateDefinition().getPossibleStates()) Block.BLOCK_STATE_REGISTRY.add(s);
    List<PalettedContainer<BlockState>> all = new ArrayList<>();
    Block[] many = net.minecraft.core.registries.BuiltInRegistries.BLOCK.stream().toArray(Block[]::new);
    Random r = new Random(7);
    for (ChunkAccess c : l.chunks) if (c != null) for (LevelChunkSection s : c.getSections()) {
      PalettedContainer<BlockState> p = s.getStates();
      int change = switch (all.size() % 12) { case 3 -> 40; case 7 -> 600; default -> 0; }; // a few built in, some with more kinds than a palette holds
      for (int i = 0; i < change; i++) p.set(r.nextInt(16), r.nextInt(16), r.nextInt(16), many[r.nextInt(change == 40 ? 12 : many.length)].defaultBlockState());
      all.add(p);
    }
    Meter m = null;
    Set<String> digests = new HashSet<>();
    int most = 0;
    for (int lap = 0; lap < LAPS; lap++) {
      if (lap <= LAPS / 2) m = new Meter();
      List<PalettedContainerRO.PackedData<BlockState>> got = new ArrayList<>(all.size());
      m.start();
      for (PalettedContainer<BlockState> p : all) got.add(p.pack(Block.BLOCK_STATE_REGISTRY, PalettedContainer.Strategy.SECTION_STATES));
      m.stop();
      long seen = 1;
      for (PalettedContainerRO.PackedData<BlockState> g : got) {
        most = Math.max(most, g.paletteEntries().size());
        for (BlockState s : g.paletteEntries()) seen = seen * 31 + Block.getId(s);
        seen = seen * 31 + (g.storage().isPresent() ? Arrays.hashCode(g.storage().get().toArray()) : 7);
      }
      digests.add(Long.toHexString(seen));
    }
    if (most <= 256) throw new Error("no section has more kinds than a palette holds: " + most);
    m.print("world-io-nbt.section-pack", all.size(), digests.size() == 1 ? digests.iterator().next() : "CHANGED-BETWEEN-LAPS");
    System.exit(0);
  }
}
