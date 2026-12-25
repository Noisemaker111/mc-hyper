// The Blood tracking sweep's JNI declaration (blood-dropin/jni.blood). Every buffer crosses as (address, element count).
package mchyper.bridge;

public final class SweepNative {
    private SweepNative() {}

    /** One more than the number of marked rows; 0 is a trap in Blood. */
    public static native long need(double px, double pz, double reach, int vx, int vz, int view, long cols, long cn, int stride,
        long seen, long sn, long force, long fn, long pending, long pn, long mark, long mn, long need, long nn);
}
