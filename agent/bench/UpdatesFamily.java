// Neighbours told of a change through the game's own updater: redstone, rails, plants, fences and things that fall off when what holds them goes, so that updates cause updates. The first and the
// last laps record every block looked at, set, broken and announced to mods, in order. See "Adding a family" in agent/README.md.
import java.util.*;
import java.nio.file.Path;
import net.minecraft.core.*;
import net.minecraft.sounds.*;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.level.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.gameevent.GameEvent;
import net.minecraft.world.level.redstone.*;
import net.neoforged.neoforge.common.NeoForge;
import net.neoforged.neoforge.event.level.BlockEvent;

public class UpdatesFamily {
  static final int CHANGES = 6000, LAPS = 40;
  static boolean watched;
  static long seen;
  static int sets, broken, announced, deep, deepest;
  static void saw(long v) { if (watched) seen = (seen ^ v) * 0x100000001b3L; }

  static class Land extends LeavesFamily.Land {
    @Override public BlockState getBlockState(BlockPos p) { if (watched) saw(p.asLong()); return p.getX() < 0 || p.getZ() < 0 || p.getX() >= LightingFamily.SIDE * 16 || p.getZ() >= LightingFamily.SIDE * 16 ? Blocks.AIR.defaultBlockState() : super.getBlockState(p); }
    @Override public boolean setBlock(BlockPos p, BlockState s, int flags, int left) {
      sets++;
      saw(p.asLong() * 31 + Block.getId(s) * 7L + flags * 3L + left);
      deepest = Math.max(deepest, ++deep);
      try { return super.setBlock(p, s, flags, left); } finally { deep--; }
    }
    @Override public boolean destroyBlock(BlockPos p, boolean drop, Entity by, int left) { broken++; saw(p.asLong() * 13 + (drop ? 1 : 0)); return setBlock(p, getFluidState(p).createLegacyBlock(), 3, left); }
    @Override public void playSeededSound(Player a, double x, double y, double z, Holder<SoundEvent> s, SoundSource o, float v, float q, long r) { }
    @Override public void playSound(Player a, BlockPos p, SoundEvent s, SoundSource o, float v, float q) { }
    @Override public void levelEvent(Player a, int k, BlockPos p, int d) { }
    @Override public void gameEvent(Holder<GameEvent> e, net.minecraft.world.phys.Vec3 v, GameEvent.Context c) { }
    @Override public void blockEvent(BlockPos p, Block b, int x, int y) { saw(p.asLong() * 17 + x); }
    @Override public void sendBlockUpdated(BlockPos p, BlockState a, BlockState b, int flags) { }
    @Override public void onBlockStateChange(BlockPos p, BlockState a, BlockState b) { }
    @Override public int getMaxLocalRawBrightness(BlockPos p) { return 12; }
    @Override public int getRawBrightness(BlockPos p, int less) { return 12; }
    @Override public <T extends Entity> List<T> getEntitiesOfClass(Class<T> c, net.minecraft.world.phys.AABB b, java.util.function.Predicate<? super T> t) { return List.of(); }
  }

  public static void main(String[] a) throws Throwable {
    Land l = LeavesFamily.land(Land.class, Path.of(a[1]));
    LeavesFamily.queues(l);
    NeoForge.EVENT_BUS.addListener((BlockEvent.NeighborNotifyEvent e) -> { announced++; saw(e.getPos().asLong() * 5 + Block.getId(e.getState())); });
    NeoForge.EVENT_BUS.start();
    BlockState wire = Blocks.REDSTONE_WIRE.defaultBlockState();
    Block[] on = { Blocks.REDSTONE_WIRE, Blocks.REDSTONE_WIRE, Blocks.REDSTONE_TORCH, Blocks.REPEATER, Blocks.POWERED_RAIL, Blocks.RAIL, Blocks.SUGAR_CANE, Blocks.OAK_FENCE, Blocks.STONE_PRESSURE_PLATE, Blocks.REDSTONE_LAMP, Blocks.REDSTONE_BLOCK, Blocks.OAK_DOOR, Blocks.OAK_TRAPDOOR, Blocks.WHITE_CARPET, Blocks.WHITE_CARPET, Blocks.COBBLESTONE_WALL, Blocks.LEVER, Blocks.STONE, Blocks.AIR, Blocks.AIR, Blocks.NOTE_BLOCK, Blocks.CACTUS };
    for (Block b : net.minecraft.core.registries.BuiltInRegistries.BLOCK) TrackingFamily.set(b, net.minecraft.world.level.block.state.BlockBehaviour.class, "drops", net.minecraft.world.level.storage.loot.BuiltInLootTables.EMPTY); // what falls is another matter, and its tables need a server
    Meter m = null;
    Set<String> digests = new HashSet<>();
    for (int lap = 0; lap < LAPS; lap++) {
      if (lap <= LAPS / 2) m = new Meter();
      watched = lap == 0 || lap >= LAPS - 2;
      TrackingFamily.set(l, Level.class, "neighborUpdater", new CollectingNeighborUpdater(l, lap == LAPS - 1 ? 40 : 1000000)); // the last with so few updates allowed that long chains are cut off
      seen = 1;
      sets = broken = announced = deepest = 0;
      l.time = 1000;
      MovementFamily.open(Level.class.getDeclaredField("subTickCount")).setLong(l, 0);
      l.random.setSeed(9);
      l.undo.clear();
      java.lang.reflect.Field burnt = MovementFamily.open(RedstoneTorchBlock.class.getDeclaredField("RECENT_TOGGLES")); // how often a torch went on and off
      ((Map<?, ?>) burnt.get(null)).clear();
      LeavesFamily.queues(l);
      Random r = new Random(3);
      int[] tops = new int[4];
      for (int s = 0; s < 4; s++) { // floors to build on
        int x = 40 + s % 2 * 60, z = 40 + s / 2 * 60, y = tops[s] = Math.max(100, LeavesFamily.top(l, x, z) + 20);
        for (int dz = 0; dz < 14; dz++) for (int dx = 0; dx < 14; dx++) { l.put(new BlockPos(x + dx, y, z + dz), Blocks.SAND.defaultBlockState()); l.put(new BlockPos(x + dx, y + 1, z + dz), (dx + dz) % 3 == 0 ? wire : Blocks.WHITE_CARPET.defaultBlockState()); }
      }
      m.start();
      for (int i = 0; i < CHANGES; i++) {
        int s = r.nextInt(4), y = tops[s] + (r.nextInt(5) == 0 ? 0 : 1 + r.nextInt(3));
        BlockPos p = new BlockPos(40 + s % 2 * 60 + r.nextInt(14), y, 40 + s / 2 * 60 + r.nextInt(14));
        Block k0 = on[r.nextInt(on.length)];
        // dust, repeaters and rails drop themselves through code that needs a server's enchantments: they stay on a floor that is never taken away
        if (y > tops[s] + 1 && (k0 instanceof RedStoneWireBlock || k0 instanceof DiodeBlock || k0 instanceof BaseRailBlock)) k0 = Blocks.WHITE_CARPET;
        BlockState b = y == tops[s] ? (r.nextBoolean() ? Blocks.SAND : Blocks.STONE).defaultBlockState() : k0.defaultBlockState();
        l.setBlock(p, b, 3, 512);
        if (i % 7 == 0) l.updateNeighborsAt(p, b.getBlock());
        if (i % 11 == 0) l.updateNeighborsAtExceptFromFacing(p, b.getBlock(), Direction.values()[r.nextInt(6)]);
        if (i % 100 == 99) { l.time++; l.blocks.tick(l.time, 65536, (q, k) -> { BlockState t = l.getBlockState(q); if (t.is(k) && !(k instanceof FallingBlock)) t.tick(l, q, l.random); }); }
      }
      m.stop();
      saw(sets); saw(broken); saw(announced); saw(l.blocks.count());
      if (watched) System.err.println(sets + " sets, " + broken + " broken, " + announced + " announced, " + deepest + " deep");
      ArrayList<Object[]> back = new ArrayList<>(l.undo);
      Collections.reverse(back);
      for (Object[] u : back) l.put((BlockPos) u[0], (BlockState) u[1]);
      if (watched) digests.add((lap == LAPS - 1 ? "cut-" : "") + Long.toHexString(seen));
    }
    if (digests.size() != 2) throw new Error("changed between laps: " + digests);
    m.print("block-tick.neighbour-updates", CHANGES, String.join("+", new TreeSet<>(digests)));
    System.exit(0);
  }
}
