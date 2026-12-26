// JNI declaration of blood-dropin/visible.blood. Every buffer crosses as (address, element count); 0 is a trap in Blood.
package mchyper.bridge;

public final class VisibleNative {
    private VisibleNative() {}

    /** One more than the number of blocks of 16 rows looked at; {@code out} gets an int of bits each, set for a row that is surely behind one of the planes. */
    public static native long hidden(long boxes, long bn, long planes, long pn, double cx, double cy, double cz, double grow, long out, long on);
}
