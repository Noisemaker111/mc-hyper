// Which advancements of a tree a player can see, after one of them was done or undone. The game goes through the whole tree again, thousands of recipes for one that was
// unlocked, and asks each whether it is done. One is seen when something below it is done, or when it, its parent or its grandparent is and nothing hides it: so only what is
// just above and just below the change can differ, and only that is looked at. Every change of a criterion is told of, whoever makes it.
package net.minecraft.server;

import java.util.*;
import java.util.function.Predicate;
import mchyper.bridge.Sights;
import net.minecraft.advancements.*;
import net.minecraft.server.advancements.AdvancementVisibilityEvaluator;

public final class HyperSight {
    /** Seen once: the first look at a tree is the game's, and many trees are never looked at again. */
    private static final Object ONCE = new Object();
    private static final byte USUAL = 0, SECRET = 1, NEVER = 2;

    /** One tree as one player has it, in the order the game comes to an answer for each: children before their parent. */
    private static final class Tree {
        final int grown = Sights.grown;
        final List<AdvancementNode> nodes = new ArrayList<>();
        final IdentityHashMap<AdvancementNode, Integer> places = new IdentityHashMap<>();
        int[] parent, first, next, below; // below: how many are done in what hangs from it, itself included
        byte[] kind;
        boolean[] done, seen;
        final BitSet changed = new BitSet(), look = new BitSet();

        void list(AdvancementNode n) {
            for (AdvancementNode c : n.children()) list(c);
            places.put(n, nodes.size());
            nodes.add(n);
        }

        /** The rule of the game's {@code evaluateVisiblityForUnfinishedNode}: itself, its parent, its grandparent. */
        boolean sees(int i) {
            if (below[i] > 0) return true;
            for (int k = 0; k < 3 && i >= 0; k++, i = parent[i]) {
                if (kind[i] == NEVER) return false;
                if (done[i]) return true;
                if (kind[i] == SECRET) return false;
            }
            return false;
        }
    }

    private static final class Watch implements Sights.Watch {
        final Tree of; final int place;
        Watch(Tree of, int place) { this.of = of; this.place = place; }
        @Override public void changed() { of.changed.set(place); }
    }

    private static boolean watch(Tree t, int i, AdvancementProgress p) {
        Object w = p.mchyper$watch;
        if (!(w instanceof Watch) || ((Watch) w).of != t) p.mchyper$watch = w = new Watch(t, i);
        for (CriterionProgress c : p.criteria.values()) c.mchyper$watch = w;
        return p.isDone();
    }

    /** Null when what the game has the player see is not what the rule says. */
    private static Tree tree(PlayerAdvancements of, AdvancementNode root) {
        Tree t = new Tree();
        t.list(root);
        int n = t.nodes.size();
        t.parent = new int[n]; t.first = new int[n]; t.next = new int[n]; t.below = new int[n];
        t.kind = new byte[n];
        t.done = new boolean[n]; t.seen = new boolean[n];
        Arrays.fill(t.first, -1);
        Arrays.fill(t.next, -1);
        t.parent[n - 1] = -1;
        for (int i = 0; i < n; i++) {
            AdvancementNode a = t.nodes.get(i);
            for (AdvancementNode c : a.children()) {
                int k = t.places.get(c);
                t.parent[k] = i;
                t.next[k] = t.first[i];
                t.first[i] = k;
                t.below[i] += t.below[k];
            }
            Optional<DisplayInfo> shown = a.advancement().display();
            t.kind[i] = !shown.isPresent() ? NEVER : shown.get().isHidden() ? SECRET : USUAL;
            t.done[i] = watch(t, i, of.getOrStartProgress(a.holder()));
            if (t.done[i]) t.below[i]++;
        }
        for (int i = 0; i < n; i++) if ((t.seen[i] = t.sees(i)) != of.visible.contains(t.nodes.get(i).holder())) {
            Sights.PART.mismatch("the game has a player " + (t.seen[i] ? "not see " : "see ") + t.nodes.get(i));
            return null;
        }
        return t;
    }

    /** Stands in for the call of {@code evaluateVisibility} in {@code updateTreeVisibility}. */
    @SuppressWarnings("unchecked")
    static void evaluate(AdvancementNode from, Predicate<AdvancementNode> done, AdvancementVisibilityEvaluator.Output out, PlayerAdvancements of) {
        if (!Sights.PART.on()) { AdvancementVisibilityEvaluator.evaluateVisibility(from, done, out); return; }
        AdvancementNode root = from.root();
        IdentityHashMap<AdvancementNode, Object> trees = (IdentityHashMap<AdvancementNode, Object>) of.mchyper$sight;
        if (trees == null) of.mchyper$sight = trees = new IdentityHashMap<>();
        Object had = trees.get(root);
        if (!(had instanceof Tree) || ((Tree) had).grown != Sights.grown) {
            AdvancementVisibilityEvaluator.evaluateVisibility(from, done, out);
            Object now = had == null ? ONCE : tree(of, root);
            if (now != null) trees.put(root, now);
            Sights.PART.fallback();
            return;
        }
        Tree t = (Tree) had;
        for (int i = t.changed.nextSetBit(0); i >= 0; i = t.changed.nextSetBit(i + 1)) {
            boolean is = watch(t, i, of.getOrStartProgress(t.nodes.get(i).holder()));
            if (is == t.done[i]) continue;
            t.done[i] = is;
            t.look.set(i);
            for (int c = t.first[i]; c >= 0; c = t.next[c]) {
                t.look.set(c);
                for (int g = t.first[c]; g >= 0; g = t.next[g]) t.look.set(g);
            }
            for (int up = i; up >= 0; up = t.parent[up]) {
                t.below[up] += is ? 1 : -1;
                t.look.set(up);
            }
        }
        t.changed.clear();
        for (int i = t.look.nextSetBit(0); i >= 0; i = t.look.nextSetBit(i + 1)) {
            boolean sees = t.sees(i);
            if (sees == t.seen[i]) continue;
            t.seen[i] = sees;
            out.accept(t.nodes.get(i), sees);
        }
        t.look.clear();
        if (!Sights.PART.sample()) return;
        int[] wrong = { 0, -1 };
        AdvancementVisibilityEvaluator.evaluateVisibility(from, done, (n, sees) -> {
            Integer i = t.places.get(n);
            if (i == null || i != wrong[0] || t.seen[i] != sees) wrong[1] = wrong[0];
            wrong[0]++;
        });
        Sights.PART.verified();
        if (wrong[1] < 0 && wrong[0] == t.nodes.size()) return;
        Sights.PART.mismatch("of " + root + " and what hangs from it the game sees something else at " + wrong[1]);
        AdvancementVisibilityEvaluator.evaluateVisibility(from, done, out); // puts it right
    }
}
