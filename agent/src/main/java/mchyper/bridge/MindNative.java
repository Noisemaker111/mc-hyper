// The Blood walk over a brain's behaviours (blood-dropin/minds.blood). Every buffer crosses as (address, element count); 0 is a trap in Blood.
package mchyper.bridge;

public final class MindNative {
    private MindNative() {}

    /** One more than how many rows could start; they are the bits of {@code out}. */
    public static native long ready(long rows, long rn, long held0, long held1, long active, long inside, long from, long out, long on);
}
