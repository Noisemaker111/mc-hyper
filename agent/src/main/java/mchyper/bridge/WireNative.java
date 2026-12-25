// The Blood packet framer's JNI declaration (blood-dropin/jni.blood). Every buffer crosses as (address, element count).
package mchyper.bridge;

public final class WireNative {
    private WireNative() {}

    /** Bytes written; 0 is a trap in Blood, negative a packet the wire cannot hold. */
    public static native long frames(long raw, long rn, long lens, long ln, int threshold, int level, long out, long on);
}
