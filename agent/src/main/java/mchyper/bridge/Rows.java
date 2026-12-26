// Which sections of each chunk column of a SectionStorage are read, and which of them hold something: bits kept beside the game's own map.
package mchyper.bridge;

import java.util.Arrays;

public final class Rows {
    private long[] keys = new long[256], read = new long[256], held = new long[256];
    private boolean[] used = new boolean[256];
    private int size;
    private boolean broken;

    /** A section's place in a packed section position: x 22 bits, z 22, y 20. */
    private static long column(long section) { return section >> 20; }

    private int at(long column) {
        int m = keys.length - 1, i = (int) (column * 0x9E3779B97F4A7C15L >>> 40) & m;
        while (used[i] && keys[i] != column) i = i + 1 & m;
        return i;
    }

    /** Called with every value the storage stores; answers the rows to keep in its field. */
    public static Object stored(Object rows, long section, Object value) {
        Rows r = rows == null ? new Rows() : (Rows) rows;
        r.put(section, true, value instanceof java.util.Optional && ((java.util.Optional<?>) value).isPresent());
        return r;
    }

    public static Object removed(Object rows, long section) {
        if (rows != null) ((Rows) rows).put(section, false, false);
        return rows;
    }

    private void put(long section, boolean isRead, boolean holds) {
        int y = (int) (section << 44 >> 44) + 32;
        if (y < 0 || y > 63) { broken = true; return; }
        int i = at(column(section));
        if (!used[i]) {
            if (!isRead) return;
            if (++size * 2 > keys.length) { grow(); i = at(column(section)); }
            used[i] = true;
            keys[i] = column(section);
        }
        long b = 1L << y;
        read[i] = isRead ? read[i] | b : read[i] & ~b;
        held[i] = holds ? held[i] | b : held[i] & ~b;
    }

    private void grow() {
        long[] k = keys, r = read, h = held;
        boolean[] u = used;
        int n = 0;
        for (int i = 0; i < k.length; i++) if (u[i] && r[i] != 0) n++;
        int cap = n * 4 > k.length ? k.length * 2 : k.length; // columns the game let go of leave here
        keys = new long[cap]; read = new long[cap]; held = new long[cap]; used = new boolean[cap];
        size = n + 1;
        for (int i = 0; i < k.length; i++) if (u[i] && r[i] != 0) {
            int j = at(k[i]);
            used[j] = true; keys[j] = k[i]; read[j] = r[i]; held[j] = h[i];
        }
    }

    /** 0 when sections low to high-1 of the column are all read and none holds anything, 1 when all are read and some does, 2 when the game must look. */
    public static int look(Object rows, int x, int z, int low, int high) {
        if (rows == null) return 2;
        Rows r = (Rows) rows;
        if (r.broken || low < -32 || high > 32 || low >= high) return 2;
        int i = r.at((long) x << 22 | z & 0x3FFFFF);
        if (!r.used[i]) return 2;
        long want = (high == 32 ? -1L : (1L << high + 32) - 1) & -1L << low + 32;
        return (r.read[i] & want) != want ? 2 : (r.held[i] & want) != 0 ? 1 : 0;
    }
}
