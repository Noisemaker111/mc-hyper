// "So many on every layer of ground": for each try the game picks a column and goes down it from the top to the first, second, third... ground, block by block,
// and stops once a whole layer has none. No block changes while it does, so a column picked again goes on from where the last look at it ended, and one
// look is a walk to where the block changes at all (src/game/.../HyperLand). The same draws in the same order, and never a block the game would not have read.
package net.minecraft.world.level.levelgen.placement;

import java.util.stream.Stream;
import mchyper.bridge.Lands;
import net.minecraft.core.BlockPos;
import net.minecraft.server.level.*;
import net.minecraft.util.RandomSource;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.levelgen.Heightmap;

final class HyperLayers {
    private static final class Column {
        final int from;
        int y, n;
        BlockState at;
        int[] ground = new int[4];

        Column(int from) { y = this.from = from; }
    }

    private HyperLayers() {}

    /** Where to place, or null when the game looks for itself. */
    static Stream<BlockPos> positions(CountOnEveryLayerPlacement rule, PlacementContext in, RandomSource random, BlockPos corner) {
        if (!Lands.LAYERS.on()) return null;
        if (in.getClass() != PlacementContext.class || in.getLevel().getClass() != WorldGenRegion.class) { Lands.LAYERS.fallback(); return null; }
        WorldGenRegion r = (WorldGenRegion) in.getLevel();
        boolean check = Lands.LAYERS.sample();
        Lands.LAYERS.count();
        Stream.Builder<BlockPos> found = Stream.builder();
        Column[] columns = new Column[256];
        BlockPos.MutableBlockPos p = new BlockPos.MutableBlockPos();
        int bottom = in.getMinBuildHeight(), layer = 0;
        boolean any;
        do {
            any = false;
            for (int i = 0; i < rule.count.sample(random); i++) {
                int dx = random.nextInt(16), dz = random.nextInt(16), x = dx + corner.getX(), z = dz + corner.getZ();
                Column c = columns[dz << 4 | dx];
                if (c == null) {
                    columns[dz << 4 | dx] = c = new Column(in.getHeight(Heightmap.Types.MOTION_BLOCKING, x, z));
                    c.at = r.getBlockState(p.set(x, c.y, z));
                }
                int y = ground(r, c, x, z, bottom, layer, p);
                if (check) {
                    int game = CountOnEveryLayerPlacement.mchyper$open$findOnGroundYPosition(in, x, c.from, z, layer);
                    if (game != y) { Lands.LAYERS.mismatch("ground " + layer + " at " + x + "," + z + " is " + game + ", not " + y); y = game; }
                }
                if (y == Integer.MAX_VALUE) continue;
                found.add(new BlockPos(x, y, z));
                any = true;
            }
            layer++;
        } while (any);
        if (check) Lands.LAYERS.verified();
        return found.build();
    }

    /** The height above the column's ground number {@code layer}, or the largest number when it has fewer. */
    private static int ground(WorldGenRegion r, Column c, int x, int z, int bottom, int layer, BlockPos.MutableBlockPos p) {
        while (c.n <= layer) {
            if (c.y <= bottom) return Integer.MAX_VALUE;
            int y = HyperLand.change(r, x, c.y, z, bottom - 1, c.at);
            if (y == Integer.MAX_VALUE) y = c.y - 1; // one block, the game's way
            if (y < bottom) { c.y = bottom; continue; }
            BlockState s = r.getBlockState(p.set(x, y, z));
            if (s != c.at) {
                if (!empty(s) && empty(c.at) && !s.is(Blocks.BEDROCK)) {
                    if (c.n == c.ground.length) c.ground = java.util.Arrays.copyOf(c.ground, c.n * 2);
                    c.ground[c.n++] = y + 1;
                }
                c.at = s;
            }
            c.y = y;
        }
        return c.ground[layer];
    }

    private static boolean empty(BlockState s) { return s.isAir() || s.is(Blocks.WATER) || s.is(Blocks.LAVA); }
}
