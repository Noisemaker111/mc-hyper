// "Is this in that tag?" (Holder.Reference.is). Each thing keeps two bits for every tag it was asked about: whether the answer is known, and the answer.
// They hang on the set of tags they were read from: a world's or datapack's new tags are a new set, and nothing read from the old one is used again.
package net.minecraft.core;

import java.util.Set;
import mchyper.bridge.Tags;
import net.minecraft.tags.TagKey;

public final class HyperTags {
    /** Tags with a number; a pack asks about some hundreds, and a mod that makes up tags as it goes must not fill memory. */
    private static final int MOST = 1024;
    /** What Set.copyOf makes. Only a set that can never change may be remembered. */
    private static final Class<?> FEW = Set.of(1).getClass(), MANY = Set.of(1, 2, 3).getClass();

    /** Never changed but for bits being added, and every bit is true for good: two threads writing at once lose at most a bit, which is then looked up again. An int is written whole, so an answer is never seen without its "known". */
    private static final class Known {
        final Set<?> tags;
        final int[] bits;
        Known(Set<?> tags, int[] bits) { this.tags = tags; this.bits = bits; }
    }

    private static final int NONE = MOST << 4;
    private static int numbers;
    private static boolean wrong;
    /** The thread whose questions are counted and sampled, the last that learned something: a count all threads write would cost more than the answer. */
    private static Thread counting;
    /** In the middle of its own memory, away from what other threads read. */
    private static final int[] asked = new int[64];

    static <T> boolean is(Holder.Reference<T> of, TagKey<T> tag) {
        Set<TagKey<T>> tags = of.tags;
        Known k = (Known) of.mchyper$known;
        if (k != null && k.tags == tags && !wrong) {
            int n = tag.mchyper$number, w = n >> 4;
            if (w < k.bits.length) { // number 0 is a tag without one: its bits are never set
                int two = k.bits[w] >>> (n << 1);
                if ((two & 1) != 0) {
                    boolean yes = (two & 2) != 0;
                    return Thread.currentThread() == counting && (++asked[32] & 63) == 0 ? sampled(tags, tag, yes) : yes;
                }
            }
        }
        return learn(of, tag, tags);
    }

    private static <T> boolean sampled(Set<TagKey<T>> tags, TagKey<T> tag, boolean yes) {
        boolean theirs = tags.contains(tag);
        Tags.PART.count(64);
        Tags.PART.verified();
        if (yes != theirs) {
            wrong = true;
            Tags.PART.mismatch(tag + " was remembered as " + yes);
        }
        return theirs;
    }

    private static <T> boolean learn(Holder.Reference<T> of, TagKey<T> tag, Set<TagKey<T>> tags) {
        boolean yes = tags.contains(tag);
        if (!Tags.PART.on() || tags.getClass() != MANY && tags.getClass() != FEW) return yes;
        int n = tag.mchyper$number;
        if (n == 0) n = number(tag);
        if (n == NONE) return yes;
        int w = n >> 4;
        Known k = (Known) of.mchyper$known;
        boolean stale = k == null || k.tags != tags;
        if (stale || w >= k.bits.length) of.mchyper$known = k = new Known(tags, stale ? new int[w + 1] : java.util.Arrays.copyOf(k.bits, w + 1));
        k.bits[w] |= (yes ? 3 : 1) << (n << 1);
        counting = Thread.currentThread();
        return yes;
    }

    private static synchronized int number(TagKey<?> tag) {
        if (tag.mchyper$number == 0) {
            if (numbers == MOST - 1) Tags.PART.fallback(); // this tag is always looked up
            tag.mchyper$number = numbers == MOST - 1 ? NONE : ++numbers;
        }
        return tag.mchyper$number;
    }
}
