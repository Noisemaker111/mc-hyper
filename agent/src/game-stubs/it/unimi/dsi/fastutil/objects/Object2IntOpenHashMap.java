// Compile-time shape of the library's class; never packed.
package it.unimi.dsi.fastutil.objects;

public class Object2IntOpenHashMap<K> implements Object2IntMap<K> {
    public int getOrDefault(Object k, int or) { return 0; }
    public int getInt(Object k) { return 0; }
}
