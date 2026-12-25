// The game's own CollisionGetter.getBlockCollisions over real chunks of a saved region: boxes the size of mobs, standing and walking on
// the surface, with blocks changing between queries. See "Adding a family" in agent/README.md.
import java.nio.file.Path;
import java.security.*;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.level.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.border.WorldBorder;
import net.minecraft.world.level.chunk.ChunkAccess;
import net.minecraft.world.level.material.FluidState;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.shapes.VoxelShape;

public class CollisionFamily {
  static final int MOBS = 1300, TICKS = 40, LAPS = 14;

  record World(LightingFamily.World w) implements CollisionGetter {
    public WorldBorder getWorldBorder() { return null; }
    public BlockGetter getChunkForCollisions(int x, int z) { return w.at(x, z); }
    public List<VoxelShape> getEntityCollisions(Entity e, AABB b) { return List.of(); }
    public int getHeight() { return w.getHeight(); }
    public int getMinBuildHeight() { return w.getMinBuildHeight(); }
    public BlockEntity getBlockEntity(BlockPos p) { return null; }
    public BlockState getBlockState(BlockPos p) { return w.getBlockState(p); }
    public FluidState getFluidState(BlockPos p) { return w.getFluidState(p); }
  }

  public static void main(String[] a) throws Exception {
    java.io.PrintStream out = System.out;
    SharedConstants.tryDetectVersion();
    Bootstrap.bootStrap();
    World w = new World(LightingFamily.load(Path.of(a[1])));
    double[][] sizes = { { 0.6, 1.95 }, { 0.9, 1.4 }, { 0.9, 0.9 }, { 0.4, 0.7 }, { 1.4, 0.9 } };
    BlockState[] placed = { Blocks.STONE.defaultBlockState(), Blocks.OAK_FENCE.defaultBlockState(), Blocks.AIR.defaultBlockState(), Blocks.OAK_SLAB.defaultBlockState(), Blocks.WATER.defaultBlockState(), Blocks.MOVING_PISTON.defaultBlockState() };
    Meter m = null;
    Set<String> digests = new HashSet<>();
    for (int lap = 0; lap < LAPS; lap++) {
      if (lap <= LAPS / 2) m = new Meter();
      Random r = new Random(5);
      double[] x = new double[MOBS], y = new double[MOBS], z = new double[MOBS];
      for (int i = 0; i < MOBS; i++) {
        x[i] = 20 + r.nextDouble() * (LightingFamily.SIDE * 16 - 40);
        z[i] = 20 + r.nextDouble() * (LightingFamily.SIDE * 16 - 40);
        BlockPos.MutableBlockPos p = new BlockPos.MutableBlockPos();
        int top = 319;
        while (top > -60 && w.getBlockState(p.set(x[i], top, z[i])).isAir()) top--;
        y[i] = top + 1;
      }
      long seen = 1;
      List<Object[]> undo = new ArrayList<>();
      m.start();
      for (int t = 0; t < TICKS; t++) {
        for (int i = 0; i < MOBS; i++) {
          double[] s = sizes[i % sizes.length];
          x[i] += (i % 7 - 3) * 0.02;
          AABB b = new AABB(x[i] - s[0] / 2, y[i], z[i] - s[0] / 2, x[i] + s[0] / 2, y[i] + s[1], z[i] + s[0] / 2).expandTowards((i % 7 - 3) * 0.1, -0.0784, (i % 5 - 2) * 0.1);
          for (VoxelShape v : w.getBlockCollisions(null, b)) {
            AABB c = v.bounds();
            seen = (seen ^ Double.doubleToLongBits(c.minX * 31 + c.minY * 961 + c.minZ)) * 0x100000001b3L + Double.doubleToLongBits(c.maxY);
          }
        }
        for (int i = 0; i < 20; i++) { // blocks change next to mobs
          int k = r.nextInt(MOBS);
          BlockPos p = BlockPos.containing(x[k] + r.nextInt(3) - 1, y[k] - 1 + r.nextInt(3), z[k] + r.nextInt(3) - 1);
          ChunkAccess c = w.w().at(p.getX() >> 4, p.getZ() >> 4);
          var section = c.getSection(c.getSectionIndex(p.getY()));
          undo.add(new Object[] { p, section.setBlockState(p.getX() & 15, p.getY() & 15, p.getZ() & 15, placed[r.nextInt(placed.length)]) });
        }
      }
      m.stop();
      Collections.reverse(undo);
      for (Object[] u : undo) {
        BlockPos p = (BlockPos) u[0];
        ChunkAccess c = w.w().at(p.getX() >> 4, p.getZ() >> 4);
        c.getSection(c.getSectionIndex(p.getY())).setBlockState(p.getX() & 15, p.getY() & 15, p.getZ() & 15, (BlockState) u[1]);
      }
      digests.add(Long.toHexString(seen));
    }
    System.setOut(out);
    m.print("entity-tick.block-collision", MOBS * TICKS, digests.size() == 1 ? digests.iterator().next() : "CHANGED-BETWEEN-LAPS");
  }
}
