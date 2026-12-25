// The Blood collision kernel's JNI declaration (blood-dropin/jni.blood). Every buffer crosses as (address, element count).
package mchyper.bridge;

public final class CollideNative {
    private CollideNative() {}

    /** One more than the number of bits set in {@code out}; 0 is a trap in Blood. */
    public static native long blocks(long maps, long mn, long q, long qn, long out, long on);
}
