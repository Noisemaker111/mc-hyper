// Two questions that making new land asks over and over, answered without the detour. No Blood; patch/AskPatch has the code of the game's around them.
package mchyper.bridge;

import java.util.*;

public final class Asks {
    private Asks() {}

    /** A chunk another thread asks the server thread for. The game queues the question and waits, however busy that thread is, though the chunk is made. */
    public static final Shadow READY = Shadow.of("worldgen-chunks.ready-chunk");
    /** TerraBlender's list of a world's biomes, worked out again for every chunk. */
    public static final Shadow KINDS = Shadow.of("worldgen-chunks.biome-list");

    /** Whether the chunk found is the answer; else the game asks as before and {@link #compare} sees both. */
    public static boolean trust() {
        if (READY.disabled()) return false;
        return !READY.sample();
    }

    /** What the server thread answered, and what was found without it (null: nothing was). */
    public static void compare(Object stock, Object found) {
        if (found == null) READY.fallback();
        else if (stock == found) READY.verified();
        else if (!READY.disabled()) READY.mismatch("the server thread gave " + stock + ", found was " + found);
    }

    private static final class Kept {
        final List<?> list;
        final Object[] had;
        final Object[] once;
        Kept(List<?> list, Object[] had, Object[] once) { this.list = list; this.had = had; this.once = once; }
    }

    private static volatile Kept[] kept = new Kept[0];

    /** {@code list.stream().distinct().collect(toList())}: a new list each time, as there. What was worked out holds while the list has the very same things in it. */
    public static List<Object> distinct(List<?> list) {
        Object[] now = list.toArray();
        for (Kept k : kept) if (k.list == list) {
            if (!same(k.had, now)) break;
            boolean check = KINDS.sample();
            if (KINDS.disabled()) break;
            List<Object> out = new ArrayList<Object>(Arrays.asList(k.once));
            if (check) {
                if (!out.equals(work(now))) { KINDS.mismatch("another list of biomes"); break; }
                KINDS.verified();
            }
            return out;
        }
        List<Object> out = work(now);
        synchronized (Asks.class) {
            List<Kept> all = new ArrayList<Kept>(Arrays.asList(kept));
            for (Iterator<Kept> i = all.iterator(); i.hasNext(); ) if (i.next().list == list) i.remove();
            if (all.size() == 16) all.remove(0);
            all.add(new Kept(list, now, out.toArray()));
            kept = all.toArray(new Kept[0]);
        }
        return out;
    }

    private static List<Object> work(Object[] now) { return new ArrayList<Object>(new LinkedHashSet<Object>(Arrays.asList(now))); }

    private static boolean same(Object[] a, Object[] b) {
        if (a.length != b.length) return false;
        for (int i = 0; i < a.length; i++) if (a[i] != b[i]) return false;
        return true;
    }
}
