// Hoppers of a base through the game's own tick and NeoForge's own inventory hooks: between chests, waiting over an empty chest, under open air with and without things lying about, in chains, before a
// full chest and into furnaces. See "Adding a family" in agent/README.md.
import java.util.*;
import java.lang.reflect.*;
import net.minecraft.core.*;
import net.minecraft.util.profiling.InactiveProfiler;
import net.minecraft.world.entity.*;
import net.minecraft.world.entity.item.ItemEntity;
import net.minecraft.world.item.*;
import net.minecraft.world.level.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.entity.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.entity.*;
import net.neoforged.neoforge.capabilities.*;

public class HopperFamily {
  static final int GROUPS = 24, TICKS = 400, LAPS = 14;
  static long seen;
  static void saw(long v) { seen = (seen ^ v) * 0x100000001b3L; }

  static class Land extends LeavesFamily.Land {
    Map<BlockPos, BlockEntity> things;
    LevelEntityGetter<Entity> near;
    int changed;
    static net.minecraft.world.item.crafting.RecipeManager recipes; // a furnace asks how long its ore takes; no recipe is there
    @Override public net.minecraft.world.item.crafting.RecipeManager getRecipeManager() { return recipes; }
    @Override public BlockEntity getBlockEntity(BlockPos p) { return things.get(p); }
    @Override public void blockEntityChanged(BlockPos p) { changed++; saw(p.asLong()); }
    @Override public LevelEntityGetter<Entity> getEntities() { return near; }
    @Override public boolean setBlock(BlockPos p, BlockState s, int flags, int left) { put(p, s); return true; }
  }

  static <T extends BlockEntity> T place(Land l, BlockPos p, BlockState s) {
    l.put(p, s);
    @SuppressWarnings("unchecked") T e = (T) ((EntityBlock) s.getBlock()).newBlockEntity(p, s);
    e.setLevel(l);
    l.things.put(p, e);
    return e;
  }

  static BlockState hopper(Direction to) { return Blocks.HOPPER.defaultBlockState().setValue(HopperBlock.FACING, to); }

  static void fill(BaseContainerBlockEntity c, int slots, int each, Item... of) { for (int i = 0; i < slots; i++) c.setItem(i, new ItemStack(of[i % of.length], each)); }

  static ItemEntity item(Land l, double x, double y, double z, int id) throws Exception {
    ItemEntity e = TrackingFamily.entity(ItemEntity.class, EntityType.ITEM, id);
    TrackingFamily.set(e, Entity.class, "level", l);
    e.setBoundingBox(new net.minecraft.world.phys.AABB(x - 0.125, y, z - 0.125, x + 0.125, y + 0.25, z + 0.125));
    return e;
  }

  public static void main(String[] a) throws Throwable {
    Land l = LeavesFamily.land(Land.class, java.nio.file.Path.of(a[1]));
    Constructor<?> made = RegisterCapabilitiesEvent.class.getDeclaredConstructor();
    made.setAccessible(true);
    CapabilityHooks.registerVanillaProviders((RegisterCapabilitiesEvent) made.newInstance());
    TrackingFamily.set(l, net.minecraft.server.level.ServerLevel.class, "dragonParts", new it.unimi.dsi.fastutil.ints.Int2ObjectOpenHashMap<>());
    Land.recipes = new net.minecraft.world.item.crafting.RecipeManager(RegistryAccess.EMPTY);
    Meter m = null;
    Set<String> digests = new HashSet<>();
    int hoppers = 0;
    for (int lap = 0; lap < LAPS; lap++) {
      if (lap <= LAPS / 2) m = new Meter();
      seen = 1;
      l.changed = 0;
      l.time = 1000;
      l.random.setSeed(4);
      l.undo.clear();
      l.things = new LinkedHashMap<>();
      EntitySectionStorage<Entity> sections = new EntitySectionStorage<>(Entity.class, k -> Visibility.TICKING);
      l.near = new LevelEntityGetterAdapter<>(new EntityLookup<>(), sections);
      List<HopperBlockEntity> all = new ArrayList<>();
      for (int g = 0; g < GROUPS; g++) {
        int x = 20 + g % 6 * 24, z = 20 + g / 6 * 24, y = 180;
        // a full chest, a hopper, a chest that fills
        fill(place(l, new BlockPos(x, y + 1, z), Blocks.CHEST.defaultBlockState()), 27, 64, Items.COBBLESTONE, Items.DIRT, Items.IRON_INGOT);
        all.add(place(l, new BlockPos(x, y, z), hopper(Direction.DOWN)));
        fill(place(l, new BlockPos(x, y - 1, z), Blocks.CHEST.defaultBlockState()), 9, 40, Items.STICK, Items.COBBLESTONE);
        // over an empty chest, with nothing to do
        place(l, new BlockPos(x + 3, y + 1, z), Blocks.CHEST.defaultBlockState());
        all.add(place(l, new BlockPos(x + 3, y, z), hopper(Direction.DOWN)));
        place(l, new BlockPos(x + 3, y - 1, z), Blocks.BARREL.defaultBlockState());
        // a chain under open air
        for (int i = 0; i < 6; i++) {
          HopperBlockEntity h = place(l, new BlockPos(x + i, y, z + 4), hopper(Direction.EAST));
          if (i == 0) fill(h, 3, 30, Items.WHEAT, Items.STICK);
          all.add(h);
        }
        place(l, new BlockPos(x + 6, y, z + 4), Blocks.CHEST.defaultBlockState());
        // before a full chest, itself full
        HopperBlockEntity stuck = place(l, new BlockPos(x + 8, y, z), hopper(Direction.DOWN));
        fill(stuck, 5, 64, Items.COAL);
        all.add(stuck);
        fill(place(l, new BlockPos(x + 8, y - 1, z), Blocks.BARREL.defaultBlockState()), 27, 64, Items.COAL);
        // a furnace fed from above and at the side, emptied below
        HopperBlockEntity ore = place(l, new BlockPos(x, y + 1, z + 8), hopper(Direction.DOWN)), coal = place(l, new BlockPos(x + 1, y, z + 8), hopper(Direction.WEST));
        fill(ore, 2, 20, Items.IRON_ORE);
        fill(coal, 1, 50, Items.COAL);
        fill(place(l, new BlockPos(x, y, z + 8), Blocks.FURNACE.defaultBlockState()), 3, 1, Items.IRON_ORE, Items.COAL, Items.IRON_INGOT);
        all.add(ore); all.add(coal);
        all.add(place(l, new BlockPos(x, y - 1, z + 8), hopper(Direction.DOWN)));
      }
      hoppers = all.size();
      BlockState[] states = all.stream().map(BlockEntity::getBlockState).toArray(BlockState[]::new);
      m.start();
      for (int t = 0; t < TICKS; t++) {
        l.time++;
        for (int i = 0; i < states.length; i++) { HopperBlockEntity h = all.get(i); HopperBlockEntity.pushItemsTick(l, h.getBlockPos(), states[i], h); }
      }
      m.stop();
      for (BlockEntity e : l.things.values()) if (e instanceof BaseContainerBlockEntity c) for (int i = 0; i < c.getContainerSize(); i++) { ItemStack s = c.getItem(i); saw(Item.getId(s.getItem()) * 100L + s.getCount()); }
      ArrayList<Object[]> back = new ArrayList<>(l.undo);
      Collections.reverse(back);
      for (Object[] u : back) l.put((BlockPos) u[0], (BlockState) u[1]);
      digests.add(Long.toHexString(seen));
    }
    System.err.println(hoppers + " hoppers, " + l.changed + " changes");
    m.print("block-entity.hoppers", hoppers * TICKS, digests.size() == 1 ? digests.iterator().next() : "CHANGED-BETWEEN-LAPS");
    System.exit(0);
  }
}
