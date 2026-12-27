// The Blood biome corner's JNI declaration (blood-dropin/zoom.blood).
package mchyper.bridge;

public final class ZoomNative {
    private ZoomNative() {}

    public static native int corner(long seed, int x, int y, int z);
}
