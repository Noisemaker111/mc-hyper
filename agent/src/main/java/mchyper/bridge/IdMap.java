// Identity hash map from objects to non-negative ints (open addressing, backward-shift delete): the tracking store's entry and holder slots.
package mchyper.bridge;

final class IdMap {
    private Object[] keys = new Object[64];
    private int[] vals = new int[64];
    private int size;

    int size() { return size; }

    int get(Object k) {
        Object[] ks = keys;
        int m = ks.length - 1;
        for (int i = mix(k) & m; ; i = (i + 1) & m) {
            Object o = ks[i];
            if (o == k) return vals[i];
            if (o == null) return -1;
        }
    }

    void put(Object k, int v) {
        if ((size + 1) * 2 > keys.length) grow();
        Object[] ks = keys;
        int m = ks.length - 1;
        for (int i = mix(k) & m; ; i = (i + 1) & m) {
            Object o = ks[i];
            if (o == k) { vals[i] = v; return; }
            if (o == null) { ks[i] = k; vals[i] = v; size++; return; }
        }
    }

    /** Removes k if it maps to v (or any value when v < 0). */
    void remove(Object k, int v) {
        Object[] ks = keys;
        int m = ks.length - 1;
        int i = mix(k) & m;
        while (true) {
            Object o = ks[i];
            if (o == null) return;
            if (o == k) break;
            i = (i + 1) & m;
        }
        if (v >= 0 && vals[i] != v) return;
        size--;
        // backward-shift deletion keeps every probe chain unbroken
        for (int j = (i + 1) & m; ; j = (j + 1) & m) {
            Object o = ks[j];
            if (o == null) break;
            int h = mix(o) & m;
            if (((j - h) & m) >= ((j - i) & m)) { ks[i] = o; vals[i] = vals[j]; i = j; }
        }
        ks[i] = null;
    }

    void clear() {
        java.util.Arrays.fill(keys, null);
        size = 0;
    }

    private void grow() {
        Object[] ok = keys;
        int[] ov = vals;
        keys = new Object[ok.length * 2];
        vals = new int[ok.length * 2];
        size = 0;
        for (int i = 0; i < ok.length; i++) if (ok[i] != null) put(ok[i], ov[i]);
    }

    private static int mix(Object k) {
        int h = System.identityHashCode(k);
        return h ^ (h >>> 16);
    }
}
