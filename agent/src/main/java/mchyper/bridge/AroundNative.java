// The Blood "what is in this box" kernel's JNI declaration (blood-dropin/jni.blood). Every buffer crosses as (address, element count).
package mchyper.bridge;

public final class AroundNative {
    private AroundNative() {}

    /** One more than the number of blocks of the box in {@code plane}; their bits, x then y then z, are added to {@code out}. 0 is a trap in Blood. */
    public static native long inPlane(long maps, long mn, long at, long an, int plane, int x, int y, int z, int w, int h, int d, long out, long on);
}
