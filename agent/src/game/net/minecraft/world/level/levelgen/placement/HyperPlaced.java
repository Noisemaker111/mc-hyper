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

    private final PlacementContext in;
    private final RandomSource random;
    private final PlacementModifier[] rules;
    private final ConfiguredFeature<?, ?> feature;
    private boolean placed;

    private HyperPlaced(PlacementContext in, RandomSource random, List<PlacementModifier> rules, ConfiguredFeature<?, ?> feature) {
        this.in = in;
        this.random = random;
        this.rules = rules.toArray(new PlacementModifier[0]);
        this.feature = feature;
    }

    /** -1 when the game does it, else whether anything was placed. */
    static int place(PlacedFeature f, PlacementContext in, RandomSource random, BlockPos p) {
        if (!Lands.PLACED.on()) return -1;
        Lands.PLACED.count();
        HyperPlaced h = new HyperPlaced(in, random, f.placement(), f.feature().value());
        h.from(0, p);
        return h.placed ? 1 : 0;
    }

    private void from(int i, BlockPos p) {
        for (; i < rules.length; i++) {
            PlacementModifier r = rules[i];
            if (r instanceof PlacementFilter) {
                if (!((PlacementFilter) r).shouldPlace(in, random, p)) return;
            } else if (REPEATS.get(r.getClass())) {
                for (int n = ((RepeatingPlacement) r).count(random, p); n > 0; n--) from(i + 1, p);
                return;
            } else {
                final int next = i + 1;
                try (Stream<BlockPos> all = r.getPositions(in, random, p)) { if (all != null) all.sequential().forEach(q -> from(next, q)); }
                return;
            }
        }
        if (feature.place(in.getLevel(), in.generator(), random, p)) placed = true;
    }
}
