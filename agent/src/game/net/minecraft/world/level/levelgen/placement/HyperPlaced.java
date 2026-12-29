// Where a feature goes: rule after rule turns each place into none, one or many. The game chains them as streams within streams, for every feature of every
// chunk and every try of a patch of plants. Most rules say yes or no, or "so many times here". Gone through one inside the other, each place all the way to the
// feature before the next, which is the order the streams have.
package net.minecraft.world.level.levelgen.placement;

import java.util.List;
import java.util.stream.Stream;
import mchyper.bridge.*;
import net.minecraft.core.BlockPos;
import net.minecraft.util.RandomSource;
import net.minecraft.world.level.levelgen.feature.ConfiguredFeature;

final class HyperPlaced {
    private static final ClassValue<Boolean> REPEATS = new ClassValue<Boolean>() {
        @Override protected Boolean computeValue(Class<?> c) { return RepeatingPlacement.class.isAssignableFrom(c) && Goals.plain(c, RepeatingPlacement.class, "getPositions", PlacementContext.class, RandomSource.class, BlockPos.class); }
    };

    private HyperPlaced() {}

    /** -1 when the game does it, else whether anything was placed. */
    static int place(PlacedFeature f, PlacementContext in, RandomSource random, BlockPos p) {
        if (!Lands.PLACED.on()) return -1;
        Lands.PLACED.count();
        List<PlacementModifier> rules = f.placement();
        return from(in, random, rules, rules.size(), f.feature().value(), 0, p) ? 1 : 0;
    }

    private static boolean from(PlacementContext in, RandomSource random, List<PlacementModifier> rules, int len, ConfiguredFeature<?, ?> feature, int i, BlockPos p) {
        for (; i < len; i++) {
            PlacementModifier r = rules.get(i);
            if (r instanceof PlacementFilter) {
                if (!((PlacementFilter) r).shouldPlace(in, random, p)) return false;
            } else if (REPEATS.get(r.getClass())) {
                boolean any = false;
                for (int n = ((RepeatingPlacement) r).count(random, p); n > 0; n--) if (from(in, random, rules, len, feature, i + 1, p)) any = true;
                return any;
            } else {
                final int next = i + 1;
                final boolean[] any = { false };
                try (Stream<BlockPos> all = r.getPositions(in, random, p)) { if (all != null) all.sequential().forEach(q -> { if (from(in, random, rules, len, feature, next, q)) any[0] = true; }); }
                return any[0];
            }
        }
        return feature.place(in.getLevel(), in.generator(), random, p);
    }
}
