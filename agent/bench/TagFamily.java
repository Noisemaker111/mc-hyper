// "Is this in that tag?" (Holder.Reference.is) with the game's own tags, asked the way a tick asks: a few tags of every block around places in a saved region, of the fluid there, and
// of items; with tags bound anew between laps, and with a tag made up on the spot. See "Adding a family" in agent/README.md.
import java.util.*;
import net.minecraft.core.*;
import net.minecraft.core.registries.*;
import net.minecraft.resources.*;
import net.minecraft.server.packs.*;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.packs.resources.*;
import net.minecraft.tags.*;
import net.minecraft.world.item.*;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;

public class TagFamily {
  static final int PLACES = 4000, LAPS = 24;

  /** The registry's tags as the game's data has them; without one of them when `less` names it. */
  static <T> void bind(Registry<T> r, String folder, TagKey<T> less) {
    try (MultiPackResourceManager all = new MultiPackResourceManager(PackType.SERVER_DATA, List.of(ServerPacksSource.createVanillaPackSource()))) {
      Map<ResourceLocation, Collection<Holder<T>>> got = new TagLoader<Holder<T>>(id -> r.getHolder(id).map(h -> (Holder<T>) h), folder).loadAndBuild(all);
      Map<TagKey<T>, List<Holder<T>>> tags = new HashMap<>();
      got.forEach((id, of) -> { TagKey<T> k = TagKey.create(r.key(), id); if (k != less) tags.put(k, List.copyOf(of)); });
      if (tags.size() < 2) throw new Error("only " + tags.size() + " tags in " + folder);
      r.resetTags();
      r.bindTags(tags);
    }
  }

  static void tags() {
    bind(BuiltInRegistries.BLOCK, "tags/block", null);
    bind(BuiltInRegistries.ITEM, "tags/item", null);
    bind(BuiltInRegistries.FLUID, "tags/fluid", null);
  }

  public static void main(String[] a) throws Throwable {
    MovementFamily.Land l = MovementFamily.land(MovementFamily.Land.class, java.nio.file.Path.of(a[1]));
    @SuppressWarnings("unchecked") TagKey<Block>[] asked = new TagKey[] { BlockTags.LOGS, BlockTags.LEAVES, BlockTags.CLIMBABLE, BlockTags.FIRE, BlockTags.DOES_NOT_BLOCK_HOPPERS, BlockTags.FENCES, BlockTags.WALLS, BlockTags.DIRT, BlockTags.INSIDE_STEP_SOUND_BLOCKS };
    @SuppressWarnings("unchecked") TagKey<Item>[] held = new TagKey[] { ItemTags.LOGS, ItemTags.PIGLIN_LOVED, ItemTags.SWORDS, ItemTags.FREEZE_IMMUNE_WEARABLES };
    ItemStack[] items = BuiltInRegistries.ITEM.stream().map(ItemStack::new).filter(s -> !s.isEmpty()).toArray(ItemStack[]::new);
    Random r = new Random(5);
    List<BlockState> around = new ArrayList<>();
    BlockPos.MutableBlockPos p = new BlockPos.MutableBlockPos();
    for (int i = 0; i < PLACES; i++) {
      int x = 8 + r.nextInt(LightingFamily.SIDE * 16 - 16), z = 8 + r.nextInt(LightingFamily.SIDE * 16 - 16), y = 200;
      while (y > -60 && l.getBlockState(p.set(x, y, z)).isAir()) y--;
      for (Direction d : Direction.values()) around.add(l.getBlockState(p.set(x + d.getStepX(), y + d.getStepY(), z + d.getStepZ())));
    }
    BlockState[] blocks = around.toArray(new BlockState[0]);
    int each = blocks.length * (asked.length + 2) + items.length * held.length;
    Meter m = null;
    Set<String> digests = new HashSet<>();
    long hits = 0;
    for (int lap = 0; lap < LAPS; lap++) {
      if (lap <= LAPS / 2) m = new Meter();
      if (lap % 6 == 0) tags();
      long seen = 1;
      m.start();
      for (BlockState s : blocks) {
        int bits = 1;
        for (TagKey<Block> t : asked) bits = bits * 2 + (s.is(t) ? 1 : 0);
        bits = bits * 2 + (s.getFluidState().is(FluidTags.WATER) ? 1 : 0);
        bits = bits * 2 + (s.getFluidState().is(FluidTags.LAVA) ? 1 : 0);
        seen = seen * 31 + bits;
      }
      for (ItemStack s : items) for (TagKey<Item> t : held) seen = seen * 3 + (s.is(t) ? 1 : 0);
      m.stop();
      // not timed: a second object for the same tag, and tags bound anew without one
      for (BlockState s : blocks) if (s.is(new TagKey<>(Registries.BLOCK, BlockTags.LOGS.location())) != s.is(BlockTags.LOGS)) throw new Error("the same tag has two answers");
      if (lap % 6 == 5) {
        bind(BuiltInRegistries.BLOCK, "tags/block", BlockTags.DIRT);
        for (BlockState s : blocks) { if (s.is(BlockTags.DIRT)) throw new Error("a tag that is gone still holds " + s); if (s.is(BlockTags.LOGS)) hits++; seen += s.is(BlockTags.LEAVES) ? 1 : 0; }
        seen -= Arrays.stream(blocks).filter(s -> s.is(BlockTags.LEAVES)).count();
      }
      digests.add(Long.toHexString(seen));
    }
    System.err.println(hits + " logs");
    m.print("game-objects.tag-check", each / 100, // a unit is 100 questions
      digests.size() == 1 ? digests.iterator().next() : "CHANGED-BETWEEN-LAPS");
    System.exit(0);
  }
}
