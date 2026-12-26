// "Which recipe fits what I hold?", asked by every furnace and machine again and again. The game tries every recipe of the kind in turn; here only those
// that take the first item held are tried, in the same order. A recipe whose rule was not read (known-recipes.txt) is always tried.
package net.minecraft.world.item.crafting;

import java.util.*;
import java.util.concurrent.ConcurrentHashMap;
import java.util.stream.Stream;
import mchyper.bridge.Recipes;
import net.minecraft.world.item.*;
import net.minecraft.world.level.Level;

@SuppressWarnings({"unchecked", "rawtypes"})
public final class HyperRecipes {
    private HyperRecipes() {}

    /** One list of recipes, by the items they can take. */
    private static final class Index {
        final List first, second;
        private int tags = -1, built;
        private boolean useless;
        private RecipeHolder[] always;
        private volatile IdentityHashMap<Item, RecipeHolder[]> by;

        Index(List first, List second) { this.first = first; this.second = second; }

        /** The recipes that could fit, in the list's order; null when the whole list has to be tried. */
        RecipeHolder[] likely(RecipeInput in) {
            if (tags != Recipes.tags) build();
            IdentityHashMap<Item, RecipeHolder[]> by = this.by;
            if (by == null) return null;
            for (int i = 0, n = in.size(); i < n; i++) {
                ItemStack s = in.getItem(i);
                if (s.isEmpty()) continue;
                RecipeHolder[] r = by.get(s.getItem());
                return r != null ? r : always;
            }
            return null; // nothing held
        }

        private synchronized void build() {
            int now = Recipes.tags;
            if (tags == now) return;
            if (useless || ++built > 64) { by = null; tags = now; return; }
            long t = System.nanoTime();
            Map<Item, List<RecipeHolder>> to = new IdentityHashMap<>();
            List<RecipeHolder> any = new ArrayList<>();
            int n = 0, unread = 0;
            Map<Class<?>, Integer> who = new HashMap<>();
            for (int part = 0; part < 2; part++) for (Object o : part == 0 ? first : second) {
                RecipeHolder h = (RecipeHolder) o;
                Set<Item> takes = takes(h.value());
                n++;
                if (takes != null) { for (Item i : takes) to.computeIfAbsent(i, k -> new ArrayList<>(any)).add(h); continue; }
                unread++;
                who.merge(h.value().getClass(), 1, Integer::sum);
                for (List<RecipeHolder> l : to.values()) l.add(h);
                any.add(h);
                if (unread > 64 && unread * 4L > (long) first.size() + second.size()) { useless = true; break; }
            }
            IdentityHashMap<Item, RecipeHolder[]> made = new IdentityHashMap<>(to.size() * 2);
            for (Map.Entry<Item, List<RecipeHolder>> e : to.entrySet()) made.put(e.getKey(), e.getValue().toArray(new RecipeHolder[0]));
            always = any.toArray(new RecipeHolder[0]);
            by = useless ? null : made;
            tags = now;
            Recipes.built(n, unread, made.size(), System.nanoTime() - t, useless, who.toString());
        }
    }

    /** Every item a recipe can take, when it takes nothing else; null when that is not known. */
    private static Set<Item> takes(Recipe<?> r) {
        if (!Recipes.read(r.getClass())) return null;
        Set<Item> all = Collections.newSetFromMap(new IdentityHashMap<>());
        for (Ingredient i : r.getIngredients()) {
            if (i.isCustom()) return null; // looks at more than the kind of item
            for (Ingredient.Value v : i.getValues()) {
                if (!Recipes.value(v.getClass())) return null;
                for (ItemStack s : v.getItems()) all.add(s.getItem());
            }
        }
        return all;
    }

    /** Stands in for {@code byType(type).stream()}, whose recipes are then asked in turn whether they match. */
    static Stream stream(Collection all, RecipeInput in, Level level, RecipeManager m, RecipeType type) {
        if (!(all instanceof List) || all.size() < 8 || !Recipes.PART.on()) return all.stream();
        ConcurrentHashMap<Object, Index> lists = (ConcurrentHashMap<Object, Index>) m.mchyper$lists;
        if (lists == null) synchronized (m) {
            if ((lists = (ConcurrentHashMap<Object, Index>) m.mchyper$lists) == null) m.mchyper$lists = lists = new ConcurrentHashMap<>();
        }
        Index x = lists.get(type);
        if (x == null || x.first != all) {
            Index was = x;
            lists.put(type, x = new Index((List) all, Collections.emptyList()));
            if (was != null) x.built = was.built;
        }
        RecipeHolder[] some = x.likely(in);
        if (some == null) { Recipes.PART.fallback(); return all.stream(); }
        if (Recipes.PART.sample() && !same(x, some, in, level)) return all.stream();
        return Arrays.stream(some);
    }

    /** FastSuite's list, which keeps the recipes safe on other threads before the rest. */
    public static Object index(List first, List second) { return new Index(first, second); }

    /** What FastSuite's list answers, found on this thread; null when it must search itself. */
    public static Optional find(Object index, RecipeInput in, Level level) {
        if (!Recipes.PART.on()) return null;
        Index x = (Index) index;
        RecipeHolder[] some = x.likely(in);
        if (some == null) { Recipes.PART.fallback(); return null; }
        if (Recipes.PART.sample() && !same(x, some, in, level)) return null;
        return Optional.ofNullable(search(Arrays.asList(some), in, level));
    }

    private static RecipeHolder search(List l, RecipeInput in, Level level) {
        for (int i = 0, n = l.size(); i < n; i++) {
            RecipeHolder h = (RecipeHolder) l.get(i);
            if (((Recipe) h.value()).matches(in, level)) return h;
        }
        return null;
    }

    private static boolean same(Index x, RecipeHolder[] some, RecipeInput in, Level level) {
        RecipeHolder got = search(Arrays.asList(some), in, level), want = search(x.first, in, level);
        if (want == null) want = search(x.second, in, level);
        Recipes.PART.verified();
        if (got == want) return true;
        Recipes.PART.mismatch("a search among " + (x.first.size() + x.second.size()) + " recipes found " + (got == null ? "none" : got.value().getClass().getName()) + ", the game " + (want == null ? "none" : want.value().getClass().getName()));
        return false;
    }
}
