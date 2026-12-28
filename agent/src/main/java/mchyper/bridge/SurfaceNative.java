// The surface calls of blood-dropin/surface.blood. Buffers cross as (address, element count). 0: Blood stopped inside the call.
package mchyper.bridge;

public final class SurfaceNative {
    private SurfaceNative() {}

    /** Goes on with a chunk's surface and says why it stopped (1 done, 2 before a column, 3 after one, 4 a question, 5 a block to place). */
    public static native long walk(long s, long ns, long code, long nc, long k, long nk, long seeds, long nse, long noise, long nn, long tab, long nt, long perm, long np, long bands, long nb, long heights, long nh, long bio, long nbi,
        long grid, long ng, long kinds, long nki, long facts, long nf, long known, long nkn, long cubes, long ncu, long corners, long nco, long moved, long nm, long runs, long nr, long count, long ncn);

    public static native long kinds(long raw, long words, int width, long of, long no, long out, long cells);

    /** One more than the place of the first run whose block has no number yet, or than their number. */
    public static native long put(long raw, long words, int width, long kinds, long cells, long runs, long nr, int from, long ids, long ni, long placed, long np);
}
