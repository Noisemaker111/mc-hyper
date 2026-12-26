// The search for beds, jobs and meeting points looks only into chunk columns that hold any; the game asks every section of every column in reach.
package net.minecraft.world.entity.ai.village.poi;

import java.util.*;
import java.util.function.Predicate;
import java.util.stream.*;
import mchyper.bridge.*;
import net.minecraft.core.*;
import net.minecraft.world.level.ChunkPos;

final class HyperPoi {
    private HyperPoi() {}

    /** Stands in for {@code getInSquare}: the same records in the same order, looked for when the stream is read. */
    static Stream<PoiRecord> inSquare(PoiManager m, Predicate<Holder<PoiType>> type, BlockPos at, int reach, PoiManager.Occupancy space) {
        return StreamSupport.stream(() -> look(m, type, at, reach, space).spliterator(), Spliterator.ORDERED, false);
    }

    private static Stream<PoiRecord> look(PoiManager m, Predicate<Holder<PoiType>> type, BlockPos at, int reach, PoiManager.Occupancy space) {
        int r = Math.floorDiv(reach, 16) + 1, cx = at.getX() >> 4, cz = at.getZ() >> 4, low = m.levelHeightAccessor.getMinSection(), high = m.levelHeightAccessor.getMaxSection();
        List<ChunkPos> some = new ArrayList<>();
        boolean known = true;
        for (int z = cz - r; z <= cz + r; z++) for (int x = cx - r; x <= cx + r; x++) {
            int is = Rows.look(m.mchyper$rows, x, z, low, high);
            if (is != 0) some.add(new ChunkPos(x, z));
            known &= is != 2;
        }
        Stream<PoiRecord> got = some.stream().flatMap(c -> m.getInChunk(type, c, space)).filter(p -> {
            BlockPos b = p.getPos();
            return Math.abs(b.getX() - at.getX()) <= reach && Math.abs(b.getZ() - at.getZ()) <= reach;
        });
        if (!known) { Around.POI.fallback(); return got; } // the game reads those columns from disk as it comes to them
        if (!Around.POI.sample()) return got;
        List<PoiRecord> is = got.collect(Collectors.toList()), want = m.mchyper$inSquare(type, at, reach, space).collect(Collectors.toList());
        Around.POI.verified();
        boolean same = is.size() == want.size();
        for (int i = 0; same && i < is.size(); i++) same = is.get(i) == want.get(i);
        if (!same) Around.POI.mismatch(want.size() + " points around " + at.getX() + " " + at.getZ() + " in the game, " + is.size() + " found");
        return want.stream();
    }
}
