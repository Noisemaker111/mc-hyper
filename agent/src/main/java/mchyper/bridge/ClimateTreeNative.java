// JNI declaration for blood-dropin/climate.blood (exported by jni.blood).
package mchyper.bridge;

final class ClimateTreeNative {
    private ClimateTreeNative() {}

    /** The leaf stock's search returns for the point, as a node index; `hint` is the thread's last leaf, or -1. */
    static native long search(long bounds, long doubles, long next, long nodes,
        long q0, long q1, long q2, long q3, long q4, long q5, long q6, long hint);
}
