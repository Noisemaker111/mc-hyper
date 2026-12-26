// Compile-time shape of the game's class; never packed.
package net.minecraft.world.entity.ai.village.poi;

import java.util.function.Predicate;
import java.util.stream.Stream;
import net.minecraft.core.*;

/** The mchyper member is added by patch/AroundPatch. */
public class PoiManager extends net.minecraft.world.level.chunk.storage.SectionStorage<PoiSection> {
    public enum Occupancy { }
    public Stream<PoiRecord> getInChunk(Predicate<Holder<PoiType>> t, net.minecraft.world.level.ChunkPos c, Occupancy o) { return null; }
    public Stream<PoiRecord> mchyper$inSquare(Predicate<Holder<PoiType>> t, BlockPos p, int r, Occupancy o) { return null; }
}
