// A vein of ore: a string of balls, and for every block in one whether it is stone the ore may replace. The game asks of each block how high the world is, whether
// this chunk's features may write there, which section it is in, and each kind of stone again. Those answers hold for a layer, a chunk, a section, and for as
// long as the block is the same one. The same balls in the same order, the same draws, and the game's own rule and write for every block that may change.
package net.minecraft.world.level.levelgen.feature;

import java.util.List;
import java.util.function.Function;
import mchyper.bridge.Lands;
import net.minecraft.core.BlockPos;
import net.minecraft.server.level.*;
import net.minecraft.util.*;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.level.levelgen.feature.configurations.OreConfiguration;
import net.minecraft.world.level.levelgen.structure.templatesystem.*;

final class HyperOre {
    private HyperOre() {}

    private static final class Scratch {
        double[] ball = new double[256];
        long[] seen = new long[512];
        double[] far = new double[64];
        final BlockPos.MutableBlockPos p = new BlockPos.MutableBlockPos();
    }

    private static final ThreadLocal<Scratch> SCRATCH = ThreadLocal.withInitial(Scratch::new);

    /** -1 when the game does it, else whether any block changed. */
    static int place(WorldGenLevel in, RandomSource random, OreConfiguration ore, double x0, double x1, double z0, double z1, double y0, double y1, int west, int bottom, int north, int wide, int high) {
        if (!Lands.ORES.on() || in.getClass() != WorldGenRegion.class) return -1;
        WorldGenRegion level = (WorldGenRegion) in;
        int reach = HyperLand.reach(level);
        if (reach < 0) { Lands.ORES.fallback(); return -1; }
        Lands.ORES.count();
        Scratch sc = SCRATCH.get();
        int n = ore.size;
        double[] ball = sc.ball.length >= n * 4 ? sc.ball : (sc.ball = new double[Math.max(n * 4, 256)]);
        for (int i = 0; i < n; i++) {
            float f = (float) i / (float) n;
            double x = Mth.lerp((double) f, x0, x1), y = Mth.lerp((double) f, y0, y1), z = Mth.lerp((double) f, z0, z1), size = random.nextDouble() * (double) n / 16.0D;
            ball[i * 4] = x;
            ball[i * 4 + 1] = y;
            ball[i * 4 + 2] = z;
            ball[i * 4 + 3] = ((double) (Mth.sin((float) Math.PI * f) + 1.0F) * size + 1.0D) / 2.0D;
        }
        for (int i = 0; i < n - 1; i++) if (!(ball[i * 4 + 3] <= 0.0D)) for (int k = i + 1; k < n; k++) { // a ball inside another one
            if (ball[k * 4 + 3] <= 0.0D) continue;
            double x = ball[i * 4] - ball[k * 4], y = ball[i * 4 + 1] - ball[k * 4 + 1], z = ball[i * 4 + 2] - ball[k * 4 + 2], r = ball[i * 4 + 3] - ball[k * 4 + 3];
            if (r * r > x * x + y * y + z * z) { if (r > 0.0D) ball[k * 4 + 3] = -1.0D; else ball[i * 4 + 3] = -1.0D; }
        }
        List<OreConfiguration.TargetBlockState> kinds = ore.targetStates;
        boolean known = true; // whether the kinds of stone go by the block alone
        for (OreConfiguration.TargetBlockState k : kinds) known &= k.target.getClass() == TagMatchTest.class || k.target.getClass() == BlockMatchTest.class;
        int cx = level.getCenter().x, cz = level.getCenter().z, low = level.getMinBuildHeight(), top = level.getMaxBuildHeight() - 1, changed = 0;
        int needSeen = (wide * high * wide >> 6) + 1;
        long[] seen = sc.seen.length >= needSeen ? sc.seen : (sc.seen = new long[needSeen]);
        java.util.Arrays.fill(seen, 0, needSeen, 0L);
        double[] far = sc.far.length >= wide + 2 ? sc.far : (sc.far = new double[wide + 2]);
        BlockPos.MutableBlockPos p = sc.p;
        BulkSectionAccess sections = new BulkSectionAccess(level);
        try {
            Function<BlockPos, BlockState> look = sections::getBlockState;
            LevelChunkSection section = null;
            int sx = 0, sy = 0, sz = 0;
            BlockState not = null;
            for (int i = 0; i < n; i++) {
                double r = ball[i * 4 + 3], bx = ball[i * 4], by = ball[i * 4 + 1], bz = ball[i * 4 + 2];
                if (r < 0.0D) continue;
                int fromX = Math.max(Mth.floor(bx - r), west), fromY = Math.max(Mth.floor(by - r), bottom), fromZ = Math.max(Mth.floor(bz - r), north);
                int toX = Math.max(Mth.floor(bx + r), fromX), toY = Math.max(Mth.floor(by + r), fromY), toZ = Math.max(Mth.floor(bz + r), fromZ);
                if (toZ - fromZ >= far.length) far = sc.far = new double[toZ - fromZ + 1];
                for (int z = fromZ; z <= toZ; z++) { double d = ((double) z + 0.5D - bz) / r; far[z - fromZ] = d * d; }
                for (int x = fromX; x <= toX; x++) {
                    double dx = ((double) x + 0.5D - bx) / r;
                    if (!(dx * dx < 1.0D)) continue;
                    boolean mayX = Math.abs((x >> 4) - cx) <= reach;
                    for (int y = Math.max(fromY, low), last = Math.min(toY, top); y <= last; y++) {
                        double dy = ((double) y + 0.5D - by) / r, flat = dx * dx + dy * dy;
                        if (!(flat < 1.0D)) continue;
                        for (int z = fromZ; z <= toZ; z++) {
                            if (!(flat + far[z - fromZ] < 1.0D)) continue;
                            int bit = x - west + (y - bottom) * wide + (z - north) * wide * high;
                            int word = bit >> 6;
                            if (word >= seen.length) {
                                seen = java.util.Arrays.copyOf(seen, word + 8);
                                if (seen.length <= 65536) sc.seen = seen;
                            } else if (word >= needSeen) {
                                java.util.Arrays.fill(seen, needSeen, word + 1, 0L);
                                needSeen = word + 1;
                            }
                            long one = 1L << bit;
                            if ((seen[word] & one) != 0L) continue;
                            seen[word] |= one;
                            if (!(mayX && Math.abs((z >> 4) - cz) <= reach) && !level.ensureCanWrite(p.set(x, y, z))) continue; // the game says so in its log
                            if (section == null || x >> 4 != sx || y >> 4 != sy || z >> 4 != sz) {
                                section = sections.getSection(p.set(x, y, z));
                                if (section == null) continue;
                                sx = x >> 4; sy = y >> 4; sz = z >> 4;
                            }
                            BlockState is = section.getBlockState(x & 15, y & 15, z & 15);
                            if (is == not) continue;
                            boolean any = false;
                            p.set(x, y, z);
                            for (OreConfiguration.TargetBlockState k : kinds) {
                                if (known && !k.target.test(is, random)) continue;
                                any = true;
                                if (!OreFeature.canPlaceOre(is, look, random, ore, k, p)) continue;
                                section.setBlockState(x & 15, y & 15, z & 15, k.state, false);
                                changed++;
                                break;
                            }
                            if (known && !any) not = is;
                        }
                    }
                }
            }
        } finally { sections.close(); }
        return changed > 0 ? 1 : 0;
    }
}
