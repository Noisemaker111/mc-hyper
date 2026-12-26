// The Blood chunk tick's JNI declarations (blood-dropin/ticks.blood). Every buffer crosses as (address, element count); 0 is a trap in Blood.
package mchyper.bridge;

public final class TickNative {
    private TickNative() {}

    /** Walks the chunks on from where {@code s} stands until the game is needed, and says why. */
    public static native long run(long rows, long rn, long maps, long mn, long order, long on, long s, long sn, long d, long dn, long caps, long cn, long ticked, long tn);

    /** A section's map from its packed palette ids. */
    public static native long map(long raw, long rn, int width, long kinds, long kn, long out, long on);
}
