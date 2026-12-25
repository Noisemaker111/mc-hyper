// A tracker entry's watcher set, wrapped at construction: every call goes to the stock set; adds and removes also flip the entry's bit in the tracking store's per-player rows.
package mchyper.bridge;

import java.util.*;
import java.util.function.Consumer;

/**
 * Wraps the set the tracker entry's constructor built (the same object stock uses), so iteration order, equality, hashing and
 * every query are the stock set's own. Every mutation reaches the delegate through add, remove, clear or the iterator's
 * remove (AbstractCollection routes addAll, removeAll, retainAll and removeIf through them), and each one that changed the set
 * is reported to {@link TrackStore}, which keeps one bit per (player key, entry) in step.
 */
public final class SeenSet<E> extends AbstractSet<E> {
    final Set<E> d;
    int slot = -1;               // the owning entry's slot in the tracking store, or -1 (bound by TrackStore.bind)

    /** The level's sweep that keeps bits of this set (HyperSweep), told instead of the store, and this set's row there. */
    public Sweeps.Watch watch;
    public int row;

    SeenSet(Set<E> d) { this.d = d; }

    @Override public boolean add(E e) {
        // already present by the watcher bit (kept equal to contains, checked on sampled sweeps): add would change nothing
        if (slot >= 0 && TrackStore.present(this, e)) return false;
        boolean r = d.add(e);
        if (r) changed(e, true);
        return r;
    }

    @Override public boolean remove(Object o) {
        // absent by the watcher bit (kept equal to contains, checked on sampled sweeps): remove would change nothing
        if (slot >= 0 && TrackStore.absent(this, o)) return false;
        boolean r = d.remove(o);
        if (r) changed(o, false);
        return r;
    }

    @Override public void clear() {
        if (d.isEmpty()) return;
        d.clear();
        if (watch != null) watch.cleared(this);
        else TrackStore.seenCleared(this);
    }

    private void changed(Object key, boolean added) {
        if (watch != null) watch.changed(this, key, added);
        else TrackStore.seenChanged(this, key, added);
    }

    @Override public Iterator<E> iterator() {
        final Iterator<E> it = d.iterator();
        return new Iterator<E>() {
            E last;
            @Override public boolean hasNext() { return it.hasNext(); }
            @Override public E next() { return last = it.next(); }
            @Override public void remove() {
                it.remove();
                changed(last, false);
            }
        };
    }

    @Override public boolean contains(Object o) { return d.contains(o); }
    @Override public int size() { return d.size(); }
    @Override public boolean isEmpty() { return d.isEmpty(); }
    @Override public Object[] toArray() { return d.toArray(); }
    @Override public <T> T[] toArray(T[] a) { return d.toArray(a); }
    @Override public void forEach(Consumer<? super E> action) { d.forEach(action); }
    @Override public Spliterator<E> spliterator() { return d.spliterator(); }
    @Override public boolean equals(Object o) { return o == this || d.equals(o); }
    @Override public int hashCode() { return d.hashCode(); }
    @Override public String toString() { return d.toString(); }
}
