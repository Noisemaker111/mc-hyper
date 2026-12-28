// Compile-time shape of the library's class; never packed.
package it.unimi.dsi.fastutil.objects;

public class ObjectOpenCustomHashSet<K> extends java.util.AbstractSet<K> {
    public ObjectOpenCustomHashSet(it.unimi.dsi.fastutil.Hash.Strategy<? super K> s) { }
    @Override public int size() { return 0; }
    @Override public java.util.Iterator<K> iterator() { return null; }
}
