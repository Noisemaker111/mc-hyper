// The Blood section packing's JNI declarations (blood-dropin/pack.blood). Every buffer crosses as (address, element count).
package mchyper.bridge;

public final class PackNative {
    private PackNative() {}

    /** Numbers a section's ids in the order they first come: how many there are, 0 a trap. {@code seen} is all 0 between calls. */
    public static native long number(long raw, long rn, int width, int cells, long seen, long sn, long order, long on, long ids, long in);

    /** Packs the numbered ids at a width, each under the name its number has: how many words. */
    public static native long pack(long ids, long in, long names, long nn, int width, long out, long on);
}
