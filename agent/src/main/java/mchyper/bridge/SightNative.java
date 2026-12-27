// The Blood line of sight's JNI declaration (blood-dropin/sight.blood). Every buffer crosses as (address, element count).
package mchyper.bridge;

public final class SightNative {
    private SightNative() {}

    /** 1 nothing is in the way, 2 a cube is, 3 the section of the cell in {@code cell} is wanted, 4 the game must judge that cell, 0 a trap. */
    public static native long sight(long maps, long mn, long ray, long rn, long cell, long cn, int go);
}
