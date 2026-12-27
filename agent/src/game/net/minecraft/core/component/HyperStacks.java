// How high an item stacks, kept beside what the item is made with. Hoppers, chests, pipes and players ask it of every slot they pass, and the game searches the item's list of components each time.
// What a single stack was given of its own is looked at before this, by the game's own code.
package net.minecraft.core.component;

import mchyper.bridge.Stacks;

public final class HyperStacks {
    private static boolean wrong;
    /** As in HyperTags: only the thread that last learned something counts, in memory no other thread reads. */
    private static Thread counting;
    private static final int[] asked = new int[64];

    /** What the item's own list says of `type`, which never changes: an item given other components gets another list. */
    static Object get(DataComponentMap.Builder.SimpleMap of, DataComponentType<?> type) {
        if (type != DataComponents.MAX_STACK_SIZE) return of.map.get(type);
        Object kept = of.mchyper$stack;
        if (kept == null || wrong) return learn(of, type);
        return Thread.currentThread() == counting && (++asked[32] & 63) == 0 ? sampled(of, type, kept) : kept;
    }

    private static Object learn(DataComponentMap.Builder.SimpleMap of, DataComponentType<?> type) {
        Object it = of.map.get(type);
        if (it instanceof Integer && Stacks.PART.on()) { // an Integer is whole for every thread that sees it
            of.mchyper$stack = it;
            counting = Thread.currentThread();
        }
        return it;
    }

    private static Object sampled(DataComponentMap.Builder.SimpleMap of, DataComponentType<?> type, Object kept) {
        Object theirs = of.map.get(type);
        Stacks.PART.count(64);
        Stacks.PART.verified();
        if (kept != theirs) {
            wrong = true;
            Stacks.PART.mismatch("an item stacking to " + theirs + " was remembered as " + kept);
        }
        return theirs;
    }
}
