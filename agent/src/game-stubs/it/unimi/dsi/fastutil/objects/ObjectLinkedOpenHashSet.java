// Compile-time shape of the game's class; never packed.
package it.unimi.dsi.fastutil.objects;
public class ObjectLinkedOpenHashSet<K> extends java.util.AbstractSet<K> {
    public ObjectListIterator<K> iterator() { return null; }
    public ObjectListIterator<K> iterator(K from) { return null; }
    public int size() { return 0; }
    public K addOrGet(K k) { return k; }
    public K removeFirst() { return null; }
    public K removeLast() { return null; }
    public boolean addAndMoveToFirst(K k) { return false; }
    public boolean addAndMoveToLast(K k) { return false; }
    public boolean trim(int n) { return false; }
    public void ensureCapacity(int n) { }
}
