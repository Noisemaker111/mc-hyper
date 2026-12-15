// Hash multiplicity index kept beside IndexedArrayList / IndexedLinkedList (Server Map F1 fix family).
// Lazily allocates only when a list reaches THRESHOLD elements and a membership query runs, checks runtime
// equals/hashCode contract consistency per element class, and shadow-verifies sampled queries against stock.
package mchyper.bridge;

import java.lang.reflect.Method;
import java.util.*;

final class ListIndex {
    static final int THRESHOLD = 16;
    /** Test-only fault injection (agent option fault=f1): flips one contains answer so shadow verification proves it catches bugs. */
    public static volatile boolean fault;

    private static final ClassValue<Boolean> SAFE_EQ = new ClassValue<Boolean>() {
        @Override protected Boolean computeValue(Class<?> type) {
            boolean eq = false, hc = false;
            for (Class<?> c = type; c != null && c != Object.class; c = c.getSuperclass()) {
                if (!eq && hasMethod(c, "equals", Object.class)) eq = true;
                if (!hc && hasMethod(c, "hashCode")) hc = true;
                if (eq && hc) return Boolean.TRUE;
            }
            return Boolean.valueOf(eq == hc);
        }
    };

    private static boolean hasMethod(Class<?> c, String name, Class<?>... params) {
        try {
            Method m = c.getDeclaredMethod(name, params);
            return !m.isSynthetic() && !m.isBridge();
        } catch (NoSuchMethodException e) {
            return false;
        }
    }

    static boolean safeClass(Class<?> c) {
        return SAFE_EQ.get(c).booleanValue();
    }

    final Shadow shadow;
    private HashMap<Object, Integer> map;
    private int nullCount;
    private boolean indexed;
    private boolean safe = true;

    ListIndex(String patchId) {
        this.shadow = Shadow.of(patchId == null || patchId.isEmpty() ? "f1" : patchId);
    }

    boolean active() {
        return safe && !shadow.disabled();
    }

    boolean sample() {
        return shadow.sample();
    }

    void onAdd(Object e) {
        if (!indexed || !safe) return;
        if (e == null) {
            nullCount++;
            return;
        }
        if (!safeClass(e.getClass())) {
            drop();
            return;
        }
        Integer c = map.get(e);
        map.put(e, c == null ? Integer.valueOf(1) : Integer.valueOf(c.intValue() + 1));
    }

    void onAddAll(Collection<?> c) {
        if (!indexed || !safe || c == null) return;
        for (Object e : c) {
            onAdd(e);
            if (!safe) return;
        }
    }

    void onRemove(Object e) {
        if (!indexed || !safe) return;
        if (e == null) {
            if (nullCount <= 0) { drop(); return; }
            nullCount--;
            return;
        }
        Integer c = map.get(e);
        if (c == null) {
            // An element's hashCode or equals mutated while inside the list: fail closed to stock.
            drop();
            return;
        }
        int n = c.intValue();
        if (n <= 1) map.remove(e);
        else map.put(e, Integer.valueOf(n - 1));
    }

    void onReplace(Object oldVal, Object newVal) {
        if (!indexed || !safe) return;
        onRemove(oldVal);
        if (safe) onAdd(newVal);
    }

    void onClear() {
        if (map != null) map.clear();
        nullCount = 0;
        indexed = false;
    }

    /** Drops the current index so the next query at >= THRESHOLD rebuilds it cleanly (used for bulk filters). */
    void invalidate() {
        map = null;
        nullCount = 0;
        indexed = false;
    }

    /** Permanently disables indexing on this list instance (subList view, unsafe equals/hashCode, or mutated key). */
    void drop() {
        safe = false;
        map = null;
        nullCount = 0;
        indexed = false;
    }

    /**
     * Fast O(1) membership answer when eligible, or null when the caller must run stock {@code super.contains(o)}.
     * Builds the index lazily on the first query once {@code list.size() >= THRESHOLD}.
     */
    Boolean fastContains(Collection<?> list, Object o) {
        if (!safe || shadow.disabled() || list.size() < THRESHOLD) return null;
        if (o != null && !safeClass(o.getClass())) return null;
        if (!indexed && !build(list)) return null;
        boolean hit = o == null ? nullCount > 0 : map.containsKey(o);
        if (fault) hit = !hit;
        return Boolean.valueOf(hit);
    }

    private boolean build(Collection<?> list) {
        HashMap<Object, Integer> m = new HashMap<Object, Integer>(Math.max(32, list.size() * 2));
        int nulls = 0;
        for (Object e : list) {
            if (e == null) {
                nulls++;
            } else {
                if (!safeClass(e.getClass())) {
                    drop();
                    return false;
                }
                Integer c = m.get(e);
                m.put(e, c == null ? Integer.valueOf(1) : Integer.valueOf(c.intValue() + 1));
            }
        }
        this.map = m;
        this.nullCount = nulls;
        this.indexed = true;
        return true;
    }

    boolean verify(boolean fast, boolean stock, Object o, int size) {
        if (fast != stock) {
            String cls = o == null ? "null" : o.getClass().getName();
            shadow.mismatch("contains(" + cls + "): index=" + fast + " stock=" + stock + " size=" + size);
            drop();
            return stock;
        }
        shadow.verified();
        return fast;
    }

    <E> Iterator<E> wrapIterator(final Iterator<E> it) {
        return new Iterator<E>() {
            private E last;
            private boolean hasLast;

            @Override public boolean hasNext() { return it.hasNext(); }

            @Override public E next() {
                last = it.next();
                hasLast = true;
                return last;
            }

            @Override public void remove() {
                it.remove();
                if (hasLast) {
                    hasLast = false;
                    onRemove(last);
                    last = null;
                } else {
                    invalidate();
                }
            }
        };
    }

    <E> ListIterator<E> wrapListIterator(final ListIterator<E> it) {
        return new ListIterator<E>() {
            private E last;
            private boolean hasLast;

            @Override public boolean hasNext() { return it.hasNext(); }
            @Override public boolean hasPrevious() { return it.hasPrevious(); }
            @Override public int nextIndex() { return it.nextIndex(); }
            @Override public int previousIndex() { return it.previousIndex(); }

            @Override public E next() {
                last = it.next();
                hasLast = true;
                return last;
            }

            @Override public E previous() {
                last = it.previous();
                hasLast = true;
                return last;
            }

            @Override public void remove() {
                it.remove();
                if (hasLast) {
                    hasLast = false;
                    onRemove(last);
                    last = null;
                } else {
                    invalidate();
                }
            }

            @Override public void set(E e) {
                it.set(e);
                if (hasLast) {
                    onReplace(last, e);
                    last = e;
                } else {
                    invalidate();
                }
            }

            @Override public void add(E e) {
                it.add(e);
                hasLast = false;
                last = null;
                onAdd(e);
            }
        };
    }
}
