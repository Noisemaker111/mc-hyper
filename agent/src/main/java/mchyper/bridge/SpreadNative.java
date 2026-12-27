// The Blood water search's JNI declaration (blood-dropin/spread.blood). Every buffer crosses as (address, element count).
package mchyper.bridge;

public final class SpreadNative {
    private SpreadNative() {}

    /** From the lowest bit, 11 bits a side (north, east, south, west): how far a way down is, 2047 where water cannot go; then a bit for each chunk looked at, then bit 60. 1 when the game must look, 0 a trap. */
    public static native long slopes(long maps, long mn, long at, long an, long kinds, long kn, int x, int y, int z);
}
