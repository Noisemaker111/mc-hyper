// The huge-page request's JNI declaration (blood-dropin/jni.blood's rules; the code is blood-dropin/pages.blood).
package mchyper.bridge;

final class PagesNative {
    private PagesNative() {}

    /** 2 more than the megabytes granted; 1 when the system refused or has none to give; 0 is a trap in Blood. {@code gather}: move what is on small pages now, 1 for compiled code, 2 for the heap too. */
    static native long ask(long maps, long n, long heap, int gather);
}
