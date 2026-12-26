// Compile-time shape of the library's class; never packed.
package it.unimi.dsi.fastutil.objects;

public interface Object2IntMap<K> { int getOrDefault(Object k, int or); int getInt(Object k); }
