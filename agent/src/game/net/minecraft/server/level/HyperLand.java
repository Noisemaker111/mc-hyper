// The land around the chunk whose features are placed. For every block a feature looks at, the game finds the chunk again (how far away it is, which step
// that distance may ask for, its holder, the step's future) and asks the world twice how high it is. The nine chunks in reach stay the same for the whole
// step: none of them can go on to its light, let alone be finished, before this one has its features. So each is found once, and blocks are read from it.
package net.minecraft.server.level;

import mchyper.bridge.Lands;
import net.minecraft.core.BlockPos;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.level.chunk.status.ChunkStatus;

public final class HyperLand {
    /** One chunk in reach. {@code land} is null unless blocks are read from it the way {@link ProtoChunk} itself does. */
    private static final class Near {
        final ChunkAccess chunk, land;
        final int bottom, top;

        Near(ChunkAccess c) {
            chunk = c;
            land = c.getClass() == ProtoChunk.class ? c : null;
            bottom = c.getMinBuildHeight();
            top = c.getMaxBuildHeight();
        }
    }

    private static final HyperLand NONE = new HyperLand(null, 0, 0, false);

    private final WorldGenRegion region;
    private final int west, north;
    private final boolean check;
    private final Near[] near = new Near[9];

    private HyperLand(WorldGenRegion r, int west, int north, boolean check) {
        region = r;
        this.west = west;
        this.north = north;
        this.check = check;
    }

    /** Null when the game answers itself. */
    private static HyperLand of(WorldGenRegion r) {
        Object is = r.mchyper$land;
        if (is == null) r.mchyper$land = is = make(r);
        return is == NONE || Lands.READS.off() ? null : (HyperLand) is;
    }

    private static HyperLand make(WorldGenRegion r) {
        if (!Lands.READS.on()) return NONE;
        if (r.getClass() != WorldGenRegion.class || r.generatingStep.targetStatus() != ChunkStatus.FEATURES) { Lands.READS.fallback(); return NONE; }
        HyperLand l = new HyperLand(r, r.getCenter().x - 1, r.getCenter().z - 1, Lands.READS.sample());
        if (l.check) Lands.READS.verified(); // from here on all its answers are compared
        return l;
    }

    /** How many chunks away its features may write, or -1 when that also goes by height (a chunk of an older, lower world). */
    public static int reach(WorldGenRegion r) { return r.center.isUpgrading() ? -1 : r.generatingStep.blockStateWriteRadius(); }

    private Near at(int x, int z) {
        int i = x - west, j = z - north;
        if ((i | j) < 0 || i > 2 || j > 2) return null;
        Near n = near[j * 3 + i];
        if (n == null) near[j * 3 + i] = n = new Near(region.getChunk(x, z, ChunkStatus.EMPTY, true));
        return n;
    }

    /** The chunk, or null when the game finds it. */
    static ChunkAccess chunk(WorldGenRegion r, int x, int z) {
        HyperLand l = of(r);
        Near n = l == null ? null : l.at(x, z);
        if (n == null) return null;
        if (l.check) {
            ChunkAccess game = r.getChunk(x, z, ChunkStatus.EMPTY, true);
            if (game != n.chunk) { Lands.READS.mismatch("chunk " + x + "," + z + " is " + game + ", not " + n.chunk); return game; }
        }
        return n.chunk;
    }

    /** The block, or null when the game looks it up. */
    static BlockState block(WorldGenRegion r, BlockPos p) {
        HyperLand l = of(r);
        return l == null ? null : l.block(p.getX(), p.getY(), p.getZ(), p);
    }

    private BlockState block(int x, int y, int z, BlockPos p) {
        Near n = at(x >> 4, z >> 4);
        if (n == null || n.land == null) return null;
        BlockState s;
        if (y < n.bottom || y >= n.top) s = Blocks.VOID_AIR.defaultBlockState();
        else {
            LevelChunkSection c = n.land.getSections()[y - n.bottom >> 4];
            s = c.hasOnlyAir() ? Blocks.AIR.defaultBlockState() : c.getBlockState(x & 15, y & 15, z & 15);
        }
        if (check) {
            BlockState game = region.getChunk(x >> 4, z >> 4, ChunkStatus.EMPTY, true).getBlockState(p);
            if (game != s) { Lands.READS.mismatch("block " + x + "," + y + "," + z + " is " + game + ", not " + s); return game; }
        }
        return s;
    }

    /**
     * Down a column from {@code y}, whose block is {@code was}, to the next height whose block is another one: that height, or {@code below} when there is
     * none above it. {@code Integer.MAX_VALUE} when the game has to look, block by block.
     */
    public static int change(WorldGenRegion r, int x, int y, int z, int below, BlockState was) {
        HyperLand l = of(r);
        Near n = l == null ? null : l.at(x >> 4, z >> 4);
        if (n == null || n.land == null) return Integer.MAX_VALUE;
        LevelChunkSection[] all = n.land.getSections();
        BlockState air = Blocks.AIR.defaultBlockState();
        for (y--; y > below; ) {
            if (y >= n.top || y < n.bottom) return Integer.MAX_VALUE;
            LevelChunkSection c = all[y - n.bottom >> 4];
            int end = Math.max(y - (y - n.bottom & 15), below + 1);
            if (c.hasOnlyAir()) {
                if (was != air) return y;
                y = end - 1;
            } else for (; y >= end; y--) if (c.getBlockState(x & 15, y & 15, z & 15) != was) return y;
        }
        return below;
    }
}
