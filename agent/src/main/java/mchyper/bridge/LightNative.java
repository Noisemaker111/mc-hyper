// The Blood lighting kernel's JNI declaration (blood-dropin/jni.blood). Every buffer crosses as (address, element count).
package mchyper.bridge;

public final class LightNative {
    private LightNative() {}

    /** Runs the increase queue: 2 done, 1 queue full, else 3 more than the index of a section to load before calling again; 0 is a trap in Blood. */
    public static native long increases(long p, long pn, long queue, long qn, long state, long sn, long cells, long cn,
        long light, long ln, long opacity, long on, long shape, long hn, long occludes, long on2, long shapes,
        long changed, long chn, long order, long orn, long seen, long sen, long affected, long an);

    /** One section's class bytes from its packed palette ids; 0 is a trap in Blood. */
    public static native long unpack(long raw, long rn, int width, long classes, long cn, long cells, long on);
}
