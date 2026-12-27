// The heap a chunk's scheduled ticks wait in. Java's PriorityQueue step for step, so ticks lie in the same places (a save writes them in that order), but what decides
// between two ticks is kept as two numbers beside them: no look into either tick, and no comparator to call.
package net.minecraft.world.ticks;

import java.util.*;
import mchyper.bridge.Queues;

public final class HyperQueue<T> extends AbstractQueue<ScheduledTick<T>> {
    private static final ScheduledTick<?>[] NONE = {};
    private static final long[] ZERO = {};
    /** A tick's place among those of its game tick: priority first, then the order they were asked for, in one number while that one has room. */
    private static final long ROOM = 1L << 59;

    private ScheduledTick<?>[] ticks = NONE;
    private long[] when = ZERO, rank = ZERO;
    private int size, changes;
    /** Java's own, in step with this one while it is compared, or in its place. */
    private PriorityQueue<ScheduledTick<T>> stock;
    private boolean replaced;
    private final Comparator<ScheduledTick<?>> order;

    private HyperQueue(Comparator<ScheduledTick<?>> order) { this.order = order; }

    /** Called in place of {@code new PriorityQueue(order)}. */
    static <T> Queue<ScheduledTick<T>> make(Comparator<ScheduledTick<?>> order) {
        if (!Queues.PART.on()) return new PriorityQueue<>(order);
        HyperQueue<T> q = new HyperQueue<>(order);
        if (Queues.PART.sample()) q.stock = new PriorityQueue<>(order);
        return q;
    }

    /** Java's own takes over, with every tick in its place: put in one after the other from the top of a heap, none moves. */
    private void replace() {
        PriorityQueue<ScheduledTick<T>> q = new PriorityQueue<>(Math.max(size, 11), order);
        for (int i = 0; i < size; i++) q.add(at(i));
        stock = q;
        replaced = true;
        ticks = NONE;
        when = rank = ZERO;
        size = 0;
    }

    @SuppressWarnings("unchecked") private ScheduledTick<T> at(int i) { return (ScheduledTick<T>) ticks[i]; }

    /** Compared with Java's own, which decides when they differ. */
    private <V> V same(V mine, V theirs, String what) {
        Queues.PART.verified();
        if (mine == theirs && size == stock.size()) return theirs;
        differ(what);
        return theirs;
    }

    private void differ(String what) {
        Queues.PART.mismatch("a chunk's ticks, " + what);
        replaced = true;
        ticks = NONE;
        when = rank = ZERO;
        size = 0;
    }

    private boolean stocked() {
        if (Queues.PART.off() && !replaced) if (stock != null) differ("a queue was wrong"); else replace();
        return replaced;
    }

    @Override public boolean offer(ScheduledTick<T> t) {
        if (stocked()) return stock.offer(t);
        long sub = t.subTickOrder();
        if (sub >= ROOM || sub <= -ROOM) { Queues.PART.fallback(); if (stock == null) replace(); else { replaced = true; ticks = NONE; when = rank = ZERO; size = 0; } return stock.offer(t); }
        changes++;
        int k = size;
        if (k == ticks.length) {
            int room = k == 0 ? 8 : k * 2;
            ticks = Arrays.copyOf(ticks, room);
            when = Arrays.copyOf(when, room);
            rank = Arrays.copyOf(rank, room);
        }
        size = k + 1;
        up(k, t, t.triggerTick(), ((long) (t.priority().ordinal() - 3) << 60) + sub);
        if (stock != null) { stock.offer(t); same(ticks[0], stock.peek(), "one put in"); }
        return true;
    }

    private void up(int k, ScheduledTick<?> t, long w, long r) {
        ScheduledTick<?>[] ticks = this.ticks;
        long[] when = this.when, rank = this.rank;
        while (k > 0) {
            int p = k - 1 >>> 1;
            long pw = when[p], pr = rank[p];
            if (w > pw || w == pw && r >= pr) break;
            ticks[k] = ticks[p];
            when[k] = pw;
            rank[k] = pr;
            k = p;
        }
        ticks[k] = t;
        when[k] = w;
        rank[k] = r;
    }

    private void down(int k, ScheduledTick<?> t, long w, long r, int n) {
        ScheduledTick<?>[] ticks = this.ticks;
        long[] when = this.when, rank = this.rank;
        for (int half = n >>> 1; k < half; ) {
            int c = 2 * k + 1, right = c + 1;
            long cw = when[c], cr = rank[c];
            if (right < n && (cw > when[right] || cw == when[right] && cr > rank[right])) { c = right; cw = when[c]; cr = rank[c]; }
            if (w < cw || w == cw && r <= cr) break;
            ticks[k] = ticks[c];
            when[k] = cw;
            rank[k] = cr;
            k = c;
        }
        ticks[k] = t;
        when[k] = w;
        rank[k] = r;
    }

    @Override public ScheduledTick<T> peek() { return size != 0 ? at(0) : replaced ? stock.peek() : null; }

    @Override public ScheduledTick<T> poll() {
        if (stocked()) return stock.poll();
        if (size == 0) return null;
        changes++;
        ScheduledTick<T> first = at(0);
        int n = --size;
        ScheduledTick<?> last = ticks[n];
        ticks[n] = null;
        if (n > 0) down(0, last, when[n], rank[n], n);
        return stock == null ? first : same(first, stock.poll(), "one taken out");
    }

    @Override public int size() { return replaced ? stock.size() : size; }

    @Override public void clear() {
        changes++;
        if (stock != null) stock.clear();
        Arrays.fill(ticks, 0, size, null);
        size = 0;
    }

    /** The tick that went to a place already passed, or null. */
    private ScheduledTick<?> removeAt(int i) {
        changes++;
        int s = --size;
        ScheduledTick<?> moved = ticks[s];
        long w = when[s], r = rank[s];
        ticks[s] = null;
        if (s == i) return null;
        down(i, moved, w, r, s);
        if (ticks[i] == moved) {
            up(i, moved, w, r);
            if (ticks[i] != moved) return moved;
        }
        return null;
    }

    @Override public Iterator<ScheduledTick<T>> iterator() {
        if (stocked()) return stock.iterator();
        if (stock != null) { // the places too must be the same: hand out Java's, and be compared again from what it leaves
            Object[] mine = Arrays.copyOf(ticks, size);
            if (!Arrays.equals(mine, stock.toArray())) { differ("their places"); return stock.iterator(); }
            Queues.PART.verified();
        }
        return new Walk();
    }

    private final class Walk implements Iterator<ScheduledTick<T>> {
        private int next, last = -1, seen = changes;
        private ArrayDeque<ScheduledTick<T>> passed;
        private ScheduledTick<T> lastPassed;
        private final Iterator<ScheduledTick<T>> theirs = stock == null ? null : stock.iterator();

        @Override public boolean hasNext() { return next < size || passed != null && !passed.isEmpty(); }

        @Override public ScheduledTick<T> next() {
            if (seen != changes) throw new ConcurrentModificationException();
            ScheduledTick<T> t = null;
            if (next < size) t = at(last = next++);
            else if (passed != null) { last = -1; t = lastPassed = passed.poll(); }
            if (t == null) throw new NoSuchElementException();
            if (theirs != null && theirs.next() != t) throw new IllegalStateException("a chunk's scheduled ticks are out of place");
            return t;
        }

        @Override public void remove() {
            if (seen != changes) throw new ConcurrentModificationException();
            if (last != -1) {
                @SuppressWarnings("unchecked") ScheduledTick<T> moved = (ScheduledTick<T>) removeAt(last);
                last = -1;
                if (moved == null) next--;
                else { if (passed == null) passed = new ArrayDeque<>(); passed.add(moved); }
            } else if (lastPassed != null) {
                for (int i = 0; i < size; i++) if (ticks[i] == lastPassed) { removeAt(i); break; }
                lastPassed = null;
            } else throw new IllegalStateException();
            seen = changes;
            if (theirs != null) theirs.remove();
        }
    }
}
