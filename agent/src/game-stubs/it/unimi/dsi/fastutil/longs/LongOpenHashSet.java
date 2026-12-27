// Compile-time shape of the library's class; never packed.
package it.unimi.dsi.fastutil.longs;

public class LongOpenHashSet {
    public boolean add(long k) { return false; }
    public boolean remove(long k) { return false; }
}
