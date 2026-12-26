// The Blood entity search's JNI declarations (blood-dropin/near.blood). Every buffer crosses as (address, element count); 0 is a trap in Blood.
package mchyper.bridge;

public final class NearNative {
    private NearNative() {}

    /** One more than the number of rows whose box touches the one given; the rows, in the game's order, are in {@code out}. */
    public static native long find(long keys, long kn, long firsts, long fn, long heads, long hn, long boxes, long bn, long kinds, long dn, long want, long wn, double ax, double ay, double az, double bx, double by, double bz, int x0, int y0, int z0, int x1, int y1, int z1, long out, long on);

    /** One more than a section's place in the table, or the free place it belongs in. */
    public static native long slot(long keys, long kn, long firsts, long fn, long key);
}
