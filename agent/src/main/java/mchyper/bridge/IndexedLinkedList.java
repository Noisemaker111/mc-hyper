// Drop-in LinkedList subclass with a synchronous lazy hash index for O(1) contains / fast-negative indexOf & remove (Server Map F1).
package mchyper.bridge;

import java.io.IOException;
import java.io.ObjectInputStream;
import java.util.*;
import java.util.function.Predicate;
import java.util.function.UnaryOperator;

public class IndexedLinkedList<E> extends LinkedList<E> {
    private static final long serialVersionUID = 1L;
    private transient ListIndex idx;
    private transient boolean inSuper;
    private transient String patchId;

    public IndexedLinkedList() { this("f1"); }
    public IndexedLinkedList(Collection<? extends E> c) { this(c, "f1"); }

    public IndexedLinkedList(String patchId) {
        super();
        this.patchId = patchId;
        this.idx = new ListIndex(patchId);
    }

    public IndexedLinkedList(Collection<? extends E> c, String patchId) {
        super(c);
        this.patchId = patchId;
        this.idx = new ListIndex(patchId);
    }

    private ListIndex idx() {
        if (idx == null) idx = new ListIndex(patchId);
        return idx;
    }

    private boolean stockContains(Object o) {
        inSuper = true;
        try { return super.contains(o); } finally { inSuper = false; }
    }

    private int stockIndexOf(Object o) {
        inSuper = true;
        try { return super.indexOf(o); } finally { inSuper = false; }
    }

    private int stockLastIndexOf(Object o) {
        inSuper = true;
        try { return super.lastIndexOf(o); } finally { inSuper = false; }
    }

    @Override public boolean contains(Object o) {
        if (inSuper) return super.contains(o);
        ListIndex ix = idx();
        Boolean fast = ix.fastContains(this, o);
        if (fast == null) return stockContains(o);
        if (ix.sample()) return ix.verify(fast.booleanValue(), stockContains(o), o, size());
        return fast.booleanValue();
    }

    @Override public int indexOf(Object o) {
        if (inSuper) return super.indexOf(o);
        ListIndex ix = idx();
        Boolean fast = ix.fastContains(this, o);
        if (fast != null && !fast.booleanValue()) {
            if (ix.sample()) {
                int stock = stockIndexOf(o);
                if (!ix.verify(false, stock >= 0, o, size())) return -1;
                return stock;
            }
            return -1;
        }
        return stockIndexOf(o);
    }

    @Override public int lastIndexOf(Object o) {
        if (inSuper) return super.lastIndexOf(o);
        ListIndex ix = idx();
        Boolean fast = ix.fastContains(this, o);
        if (fast != null && !fast.booleanValue()) {
            if (ix.sample()) {
                int stock = stockLastIndexOf(o);
                if (!ix.verify(false, stock >= 0, o, size())) return -1;
                return stock;
            }
            return -1;
        }
        return stockLastIndexOf(o);
    }

    @Override public boolean add(E e) {
        if (inSuper) return super.add(e);
        inSuper = true;
        try {
            boolean r = super.add(e);
            if (r) idx().onAdd(e);
            return r;
        } finally { inSuper = false; }
    }

    @Override public void add(int index, E element) {
        if (inSuper) { super.add(index, element); return; }
        inSuper = true;
        try {
            super.add(index, element);
            idx().onAdd(element);
        } finally { inSuper = false; }
    }

    @Override public void addFirst(E e) {
        if (inSuper) { super.addFirst(e); return; }
        inSuper = true;
        try {
            super.addFirst(e);
            idx().onAdd(e);
        } finally { inSuper = false; }
    }

    @Override public void addLast(E e) {
        if (inSuper) { super.addLast(e); return; }
        inSuper = true;
        try {
            super.addLast(e);
            idx().onAdd(e);
        } finally { inSuper = false; }
    }

    @Override public boolean offer(E e) {
        if (inSuper) return super.offer(e);
        inSuper = true;
        try {
            boolean r = super.offer(e);
            if (r) idx().onAdd(e);
            return r;
        } finally { inSuper = false; }
    }

    @Override public boolean offerFirst(E e) {
        if (inSuper) return super.offerFirst(e);
        inSuper = true;
        try {
            boolean r = super.offerFirst(e);
            if (r) idx().onAdd(e);
            return r;
        } finally { inSuper = false; }
    }

    @Override public boolean offerLast(E e) {
        if (inSuper) return super.offerLast(e);
        inSuper = true;
        try {
            boolean r = super.offerLast(e);
            if (r) idx().onAdd(e);
            return r;
        } finally { inSuper = false; }
    }

    @Override public void push(E e) {
        if (inSuper) { super.push(e); return; }
        inSuper = true;
        try {
            super.push(e);
            idx().onAdd(e);
        } finally { inSuper = false; }
    }

    @Override public boolean addAll(Collection<? extends E> c) {
        if (inSuper) return super.addAll(c);
        inSuper = true;
        try {
            int before = size();
            boolean r = super.addAll(c);
            if (r) {
                if (size() - before == c.size()) idx().onAddAll(c);
                else idx().invalidate();
            }
            return r;
        } finally { inSuper = false; }
    }

    @Override public boolean addAll(int index, Collection<? extends E> c) {
        if (inSuper) return super.addAll(index, c);
        inSuper = true;
        try {
            int before = size();
            boolean r = super.addAll(index, c);
            if (r) {
                if (size() - before == c.size()) idx().onAddAll(c);
                else idx().invalidate();
            }
            return r;
        } finally { inSuper = false; }
    }

    @Override public E set(int index, E element) {
        if (inSuper) return super.set(index, element);
        inSuper = true;
        try {
            E prev = super.set(index, element);
            idx().onReplace(prev, element);
            return prev;
        } finally { inSuper = false; }
    }

    @Override public E remove() {
        if (inSuper) return super.remove();
        inSuper = true;
        try {
            E prev = super.remove();
            idx().onRemove(prev);
            return prev;
        } finally { inSuper = false; }
    }

    @Override public E remove(int index) {
        if (inSuper) return super.remove(index);
        inSuper = true;
        try {
            E prev = super.remove(index);
            idx().onRemove(prev);
            return prev;
        } finally { inSuper = false; }
    }

    @Override public E removeFirst() {
        if (inSuper) return super.removeFirst();
        inSuper = true;
        try {
            E prev = super.removeFirst();
            idx().onRemove(prev);
            return prev;
        } finally { inSuper = false; }
    }

    @Override public E removeLast() {
        if (inSuper) return super.removeLast();
        inSuper = true;
        try {
            E prev = super.removeLast();
            idx().onRemove(prev);
            return prev;
        } finally { inSuper = false; }
    }

    @Override public E pop() {
        if (inSuper) return super.pop();
        inSuper = true;
        try {
            E prev = super.pop();
            idx().onRemove(prev);
            return prev;
        } finally { inSuper = false; }
    }

    @Override public E poll() {
        if (inSuper) return super.poll();
        int before = size();
        inSuper = true;
        try {
            E prev = super.poll();
            if (size() < before) idx().onRemove(prev);
            return prev;
        } finally { inSuper = false; }
    }

    @Override public E pollFirst() {
        if (inSuper) return super.pollFirst();
        int before = size();
        inSuper = true;
        try {
            E prev = super.pollFirst();
            if (size() < before) idx().onRemove(prev);
            return prev;
        } finally { inSuper = false; }
    }

    @Override public E pollLast() {
        if (inSuper) return super.pollLast();
        int before = size();
        inSuper = true;
        try {
            E prev = super.pollLast();
            if (size() < before) idx().onRemove(prev);
            return prev;
        } finally { inSuper = false; }
    }

    @Override public boolean remove(Object o) {
        if (inSuper) return super.remove(o);
        ListIndex ix = idx();
        Boolean fast = ix.fastContains(this, o);
        if (fast != null && !fast.booleanValue()) {
            if (!ix.sample()) return false;
            inSuper = true;
            try {
                boolean stock = super.remove(o);
                ix.verify(false, stock, o, size());
                return stock;
            } finally { inSuper = false; }
        }
        inSuper = true;
        try {
            boolean r = super.remove(o);
            if (r) ix.onRemove(o);
            return r;
        } finally { inSuper = false; }
    }

    @Override public boolean removeFirstOccurrence(Object o) {
        if (inSuper) return super.removeFirstOccurrence(o);
        return remove(o);
    }

    @Override public boolean removeLastOccurrence(Object o) {
        if (inSuper) return super.removeLastOccurrence(o);
        ListIndex ix = idx();
        Boolean fast = ix.fastContains(this, o);
        if (fast != null && !fast.booleanValue()) {
            if (!ix.sample()) return false;
            inSuper = true;
            try {
                boolean stock = super.removeLastOccurrence(o);
                ix.verify(false, stock, o, size());
                return stock;
            } finally { inSuper = false; }
        }
        inSuper = true;
        try {
            boolean r = super.removeLastOccurrence(o);
            if (r) ix.onRemove(o);
            return r;
        } finally { inSuper = false; }
    }

    @Override public void clear() {
        if (inSuper) { super.clear(); return; }
        inSuper = true;
        try {
            super.clear();
            idx().onClear();
        } finally { inSuper = false; }
    }

    @Override public boolean removeAll(Collection<?> c) {
        if (inSuper) return super.removeAll(c);
        inSuper = true;
        try {
            boolean r = super.removeAll(c);
            if (r) idx().invalidate();
            return r;
        } finally { inSuper = false; }
    }

    @Override public boolean retainAll(Collection<?> c) {
        if (inSuper) return super.retainAll(c);
        inSuper = true;
        try {
            boolean r = super.retainAll(c);
            if (r) idx().invalidate();
            return r;
        } finally { inSuper = false; }
    }

    @Override public boolean removeIf(Predicate<? super E> filter) {
        if (inSuper) return super.removeIf(filter);
        inSuper = true;
        try {
            boolean r = super.removeIf(filter);
            if (r) idx().invalidate();
            return r;
        } finally { inSuper = false; }
    }

    @Override public void replaceAll(UnaryOperator<E> operator) {
        if (inSuper) { super.replaceAll(operator); return; }
        inSuper = true;
        try {
            super.replaceAll(operator);
            idx().invalidate();
        } finally { inSuper = false; }
    }

    @Override public Iterator<E> iterator() {
        return idx().active() ? idx().wrapIterator(super.iterator()) : super.iterator();
    }

    @Override public ListIterator<E> listIterator() {
        return idx().active() ? idx().wrapListIterator(super.listIterator()) : super.listIterator();
    }

    @Override public ListIterator<E> listIterator(int index) {
        return idx().active() ? idx().wrapListIterator(super.listIterator(index)) : super.listIterator(index);
    }

    @Override public Iterator<E> descendingIterator() {
        return idx().active() ? idx().wrapIterator(super.descendingIterator()) : super.descendingIterator();
    }

    @Override public List<E> subList(int fromIndex, int toIndex) {
        idx().drop();
        return super.subList(fromIndex, toIndex);
    }

    @Override public Object clone() {
        inSuper = true;
        try {
            IndexedLinkedList<?> copy = (IndexedLinkedList<?>) super.clone();
            copy.idx = new ListIndex(patchId);
            copy.inSuper = false;
            return copy;
        } finally {
            inSuper = false;
        }
    }

    private void readObject(ObjectInputStream s) throws IOException, ClassNotFoundException {
        s.defaultReadObject();
        this.idx = new ListIndex(patchId);
        this.inSuper = false;
    }
}
