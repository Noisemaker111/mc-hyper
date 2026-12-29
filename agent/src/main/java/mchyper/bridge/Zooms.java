// Which of the eight corners around a block its biome comes from (patch/ZoomPatch). Asked by any thread: the world is made on many.
package mchyper.bridge;

public final class Zooms {
    private Zooms() {}

    public static final Around.Part PART = new Around.Part("worldgen-chunks.biome-corner");

    /** The corner (4 the higher x, 2 the higher y, 1 the higher z) for a block less two, or -1 when the game must look. */
    public static int corner(long seed, int x, int y, int z) {
        if (!PART.on() || !NativeLib.loaded()) return -1;
        int c = ZoomNative.corner(seed, x, y, z);
        if (!PART.sample()) return c;
        int want = plain(seed, x, y, z);
        PART.verified();
        if (c != want) PART.mismatch("the biome of " + x + " " + y + " " + z + " comes from corner " + c + " in Blood, " + want + " in the game");
        return want;
    }

    /** The game's own sums (BiomeManager.getBiome). */
    static int plain(long seed, int x, int y, int z) {
        int at = 0;
        double best = Double.POSITIVE_INFINITY;
        for (int i = 0; i < 8; i++) {
            long qx = (x >> 2) + (i >> 2), qy = (y >> 2) + (i >> 1 & 1), qz = (z >> 2) + (i & 1), v = seed;
            for (int k = 0; k < 2; k++) v = next(next(next(v, qx), qy), qz);
            double dx = (x & 3) / 4.0 - (i >> 2) + fiddle(v), dy = (y & 3) / 4.0 - (i >> 1 & 1) + fiddle(v = next(v, seed)), dz = (z & 3) / 4.0 - (i & 1) + fiddle(next(v, seed)), d = dz * dz + dy * dy + dx * dx;
            if (best > d) { at = i; best = d; }
        }
        return at;
    }

    private static long next(long v, long add) { return v * (v * 6364136223846793005L + 1442695040888963407L) + add; }

    private static double fiddle(long v) { return ((v >> 24 & 1023) / 1024.0 - 0.5) * 0.9; }
}
