// The Blood class scanner's JNI declaration (blood-dropin/jni.blood).
package mchyper.bridge;

final class ClassesNative {
    private ClassesNative() {}

    /** {@link Classes}'s flags, with the offset of the superclass's name from bit 8; 0 is a trap in Blood. */
    static native long facts(long bytes, long n);
}
