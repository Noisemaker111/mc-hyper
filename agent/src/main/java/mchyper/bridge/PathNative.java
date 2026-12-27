// The Blood path search's JNI declaration (blood-dropin/path.blood). Every buffer crosses as (address, element count).
package mchyper.bridge;

public final class PathNative {
    private PathNative() {}

    /** Two more than the number of nodes made; 1 when the game must search, 2 when it is to judge one box (then call again), 0 a trap; else minus one more than the place in the grid of a section without a map. */
    public static native long find(long maps, long mn, long grid, long gn, long kinds, long kn, long tops, long tn, long mover, long pn, long body, long dn, int type, double cost, long m, long mm, long f, long fn, long t, long tt);
}
