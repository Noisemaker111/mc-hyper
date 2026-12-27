// Compile-time shape of the library's class; never packed.
package it.unimi.dsi.fastutil.longs;

public interface Long2ObjectMap<V> {
    interface Entry<V> {
        long getLongKey();
        V getValue();
    }
    interface FastEntrySet<V> extends it.unimi.dsi.fastutil.objects.ObjectSet<Entry<V>> { }
    it.unimi.dsi.fastutil.objects.ObjectSet<Entry<V>> long2ObjectEntrySet();
    V get(long key);
}
