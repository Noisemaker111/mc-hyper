// "Is a tick of this kind waiting at this place?": the ticks a chunk has, found by the place as one number. The game's set looks into a tick and its position for every tick it passes.
package net.minecraft.world.ticks;

import it.unimi.dsi.fastutil.Hash;
import it.unimi.dsi.fastutil.objects.ObjectOpenCustomHashSet;
import java.util.*;
import mchyper.bridge.Queues;
import net.minecraft.core.BlockPos;

public final class HyperTickSet extends AbstractSet<ScheduledTick<?>> {
    private static final ScheduledTick<?>[] NONE = new ScheduledTick<?>[1];
    private static final long[] ZERO = new long[1];

    private long[] places = ZERO;
    private ScheduledTick<?>[] ticks = NONE;
    private int size;
    private final Hash.Strategy<ScheduledTick<?>> same;
    /** The game's own: for ticks further out than a place fits in one number, which no world has. */
    private Set<ScheduledTick<?>> far;
    /** The game's own, in step with this one while it is compared. */
    private Set<ScheduledTick<?>> stock;

    private HyperTickSet(Hash.Strategy<ScheduledTick<?>> same) { this.same = same; }

    /** Called in place of {@code new ObjectOpenCustomHashSet(same)}. */
    static Set<ScheduledTick<?>> make(Hash.Strategy<ScheduledTick<?>> same) {
        if (!Queues.PART.on()) return new ObjectOpenCustomHashSet<>(same);
        HyperTickSet s = new HyperTickSet(same);
        if (Queues.PART.sample()) s.stock = new ObjectOpenCustomHashSet<>(same);
        return s;
    }

    private static boolean fits(int x, int y, int z) { return x << 6 >> 6 == x && z << 6 >> 6 == z && y << 20 >> 20 == y; }

    private static long place(int x, int y, int z) { return (long) (x & 0x3FFFFFF) << 38 | (long) (z & 0x3FFFFFF) << 12 | y & 0xFFF; }

    private static int slot(long place, int mask) {
        long h = place * 0x9E3779B97F4A7C15L;
        return (int) (h ^ h >>> 32) & mask;
    }

    private boolean answer(boolean mine, boolean theirs) {
        Queues.PART.verified();
        if (mine != theirs || size() != stock.size()) { Queues.PART.mismatch("which ticks a chunk has"); replace(); }
        return theirs;
    }

    /** The game's own answers from here on. */
    private void replace() {
        if (stock == null) for (ScheduledTick<?> t : this) (stock == null ? stock = new ObjectOpenCustomHashSet<>(same) : stock).add(t);
        far = stock == null ? new ObjectOpenCustomHashSet<>(same) : stock;
        stock = null;
        places = null;
        ticks = NONE;
        size = 0;
    }

    private boolean stocked() {
        if (places != null && Queues.PART.off()) replace();
        return places == null;
    }

    @Override public boolean add(ScheduledTick<?> t) {
        if (stocked()) return far.add(t);
        boolean mine = put(t);
        return stock == null ? mine : answer(mine, stock.add(t));
    }

    private boolean put(ScheduledTick<?> t) {
        BlockPos p = t.pos();
        Object type = Objects.requireNonNull(t.type());
        int x = p.getX(), y = p.getY(), z = p.getZ();
        if (!fits(x, y, z)) return (far == null ? far = new ObjectOpenCustomHashSet<>(same) : far).add(t);
        long at = place(x, y, z);
        int mask = ticks.length - 1, i = slot(at, mask);
        for (ScheduledTick<?> had; (had = ticks[i]) != null; i = i + 1 & mask) if (places[i] == at && had.type() == type) return false;
        if (size + 1 > ticks.length >> 1) {
            grow();
            mask = ticks.length - 1;
            for (i = slot(at, mask); ticks[i] != null; ) i = i + 1 & mask;
        }
        places[i] = at;
        ticks[i] = t;
        size++;
        return true;
    }

    private void grow() {
        ScheduledTick<?>[] was = ticks;
        long[] from = places;
        int room = Math.max(16, was.length * 2), mask = room - 1;
        ticks = new ScheduledTick<?>[room];
        places = new long[room];
        for (int k = 0; k < was.length; k++) if (was[k] != null) {
            int i = slot(from[k], mask);
            while (ticks[i] != null) i = i + 1 & mask;
            ticks[i] = was[k];
            places[i] = from[k];
        }
    }

    private int find(ScheduledTick<?> t, long at) {
        Object type = Objects.requireNonNull(t.type());
        int mask = ticks.length - 1;
        for (int i = slot(at, mask); ; i = i + 1 & mask) {
            ScheduledTick<?> had = ticks[i];
            if (had == null) return -1;
            if (places[i] == at && had.type() == type) return i;
        }
    }

    @Override public boolean contains(Object o) {
        if (stocked()) return far.contains(o);
        if (!(o instanceof ScheduledTick)) return false;
        ScheduledTick<?> t = (ScheduledTick<?>) o;
        BlockPos p = t.pos();
        int x = p.getX(), y = p.getY(), z = p.getZ();
        boolean mine = fits(x, y, z) ? find(t, place(x, y, z)) >= 0 : far != null && far.contains(t);
        return stock == null ? mine : answer(mine, stock.contains(o));
    }

    @Override public boolean remove(Object o) {
        if (stocked()) return far.remove(o);
        if (!(o instanceof ScheduledTick)) return false;
        ScheduledTick<?> t = (ScheduledTick<?>) o;
        boolean mine = take(t);
        return stock == null ? mine : answer(mine, stock.remove(o));
    }

    private boolean take(ScheduledTick<?> t) {
        BlockPos p = t.pos();
        int x = p.getX(), y = p.getY(), z = p.getZ();
        if (!fits(x, y, z)) return far != null && far.remove(t);
        int i = find(t, place(x, y, z));
        if (i < 0) return false;
        size--;
        int mask = ticks.length - 1;
        for (int k = i; ; ) { // those behind it move up, so that no gap ends a search early
            k = k + 1 & mask;
            if (ticks[k] == null) break;
            if ((k - slot(places[k], mask) & mask) < (k - i & mask)) continue;
            ticks[i] = ticks[k];
            places[i] = places[k];
            i = k;
        }
        ticks[i] = null;
        return true;
    }

    @Override public int size() { return size + (far == null ? 0 : far.size()); }

    @Override public void clear() {
        if (size > 0) Arrays.fill(ticks, null);
        size = 0;
        if (far != null) far.clear();
        if (stock != null) stock.clear();
    }

    /** Every tick, in no order; none may be taken out on the way. */
    @Override public Iterator<ScheduledTick<?>> iterator() {
        ArrayList<ScheduledTick<?>> all = new ArrayList<>(size());
        for (ScheduledTick<?> t : ticks) if (t != null) all.add(t);
        if (far != null) all.addAll(far);
        return Collections.unmodifiableList(all).iterator();
    }
}
