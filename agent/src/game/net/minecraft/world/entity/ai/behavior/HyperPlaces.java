// The places a creature may leap to, drawn by weight, one after another until one will do. The game adds up every weight and walks the list again for each
// draw; here the sums are kept in a tree (Fenwick's), so a draw and what it takes away cost a few steps. The one random number, what it names, and what
// is left in the game's list are the same.
package net.minecraft.world.entity.ai.behavior;

import java.util.*;
import mchyper.bridge.Goals;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.util.random.WeightedRandom;

final class HyperPlaces {
    /** A list this short is drawn from as fast by the game. */
    private static final int FEW = 16;

    private final List<LongJumpToRandomPos.PossibleJump> list;
    private final LongJumpToRandomPos.PossibleJump[] all;
    /** For each node, its sum of weights and how many places it still has. */
    private final int[] tree;
    private int total, left;

    private HyperPlaces(List<LongJumpToRandomPos.PossibleJump> l, int total) {
        list = l;
        all = l.toArray(new LongJumpToRandomPos.PossibleJump[0]);
        left = all.length;
        this.total = total;
        tree = new int[2 * left + 2];
        for (int i = 1; i <= left; i++) {
            int up = i + (i & -i);
            tree[2 * i] += all[i - 1].getWeight().asInt();
            tree[2 * i + 1]++;
            if (up <= left) { tree[2 * up] += tree[2 * i]; tree[2 * up + 1] += tree[2 * i + 1]; }
        }
    }

    private static HyperPlaces of(List<LongJumpToRandomPos.PossibleJump> l) {
        if (l.getClass() != ArrayList.class) return null;
        long sum = 0;
        for (LongJumpToRandomPos.PossibleJump p : l) {
            if (p == null || p.getClass() != LongJumpToRandomPos.PossibleJump.class) return null;
            sum += p.getWeight().asInt();
        }
        return sum <= 0 || sum > Integer.MAX_VALUE ? null : new HyperPlaces(l, (int) sum);
    }

    /** The place drawn, taken from the list; null when the game draws itself. */
    static Optional<LongJumpToRandomPos.PossibleJump> draw(LongJumpToRandomPos<?> by, ServerLevel level) {
        List<LongJumpToRandomPos.PossibleJump> l = by.jumpCandidates;
        if (l.size() < FEW || !Goals.JUMP.on()) return null;
        HyperPlaces p = (HyperPlaces) by.mchyper$places;
        if (p == null || p.list != l || p.left != l.size()) by.mchyper$places = p = of(l);
        if (p == null) { Goals.JUMP.fallback(); return null; }
        boolean check = Goals.JUMP.sample();
        if (check && WeightedRandom.getTotalWeight(l) != p.total) { Goals.JUMP.mismatch("the sum of the weights"); return null; }
        int r = level.random.nextInt(p.total), at = 0, before = 0, less = r;
        for (int step = Integer.highestOneBit(p.all.length); step != 0; step >>= 1) {
            int k = at + step;
            if (k > p.all.length || p.tree[2 * k] > less) continue;
            less -= p.tree[2 * k];
            before += p.tree[2 * k + 1];
            at = k;
        }
        LongJumpToRandomPos.PossibleJump got = p.all[at];
        if (check || l.get(before) != got) {
            LongJumpToRandomPos.PossibleJump own = WeightedRandom.getWeightedItem(l, r).get();
            if (own != got || l.get(before) != got) {
                Goals.JUMP.mismatch("another place drawn");
                l.remove(own);
                return Optional.of(own);
            }
            Goals.JUMP.verified();
        }
        l.remove(before);
        int w = got.getWeight().asInt();
        for (int i = at + 1; i <= p.all.length; i += i & -i) { p.tree[2 * i] -= w; p.tree[2 * i + 1]--; }
        p.total -= w;
        p.left--;
        return Optional.of(got);
    }
}
