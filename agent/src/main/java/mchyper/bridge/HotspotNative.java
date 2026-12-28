// Java's own compiler limits: the JNI declarations (blood-dropin/jni.blood's rules; the code is blood-dropin/hotspot.blood).
package mchyper.bridge;

final class HotspotNative {
    private HotspotNative() {}

    /** Where the setting is kept; 1 when this Java does not say; 0 is a trap in Blood. The name is ASCII, by address and length. */
    static native long find(long name, long n);

    /** 2 more than what the setting was; with {@code set} 1 it is {@code value} from now on. */
    static native long swap(long at, long value, int set);
}
