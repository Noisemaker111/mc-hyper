// The Blood movement kernels' JNI declarations (blood-dropin/jni.blood). Every buffer crosses as (address, element count).
package mchyper.bridge;

public final class MoveNative {
    private MoveNative() {}

    /** 1: the game must answer. 2: nothing is in the way. 3: {@code out} holds how far the entity gets. 0 is a trap in Blood. */
    public static native long step(long maps, long mn, long at, long an, long q, long qn, int ground, long out, long on, long found, long fn);

    /** 1: the game must answer. 2: it stands on no block. 3: {@code found} starts with that block's x, y, z. 0 is a trap in Blood. */
    public static native long standsOn(long maps, long mn, long at, long an, long q, long qn, long found, long fn);

    /**
     * 0 is a trap in Blood, 1: the game must answer. Else 2 more than how many blocks only the game can judge are in or beside the box, plus {@link #WET} for a fluid
     * there, plus {@link #FULL} for a whole cube in it. {@code found} gets that cube, then the others, x, y, z each.
     */
    public static native long standingIn(long maps, long mn, long at, long an, double ax, double ay, double az, double bx, double by, double bz, long found, long fn);

    public static final int WET = 65536, FULL = 2 * WET;
}
