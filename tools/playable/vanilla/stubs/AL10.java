package org.lwjgl.openal;
public class AL10 {
    /** What the sound card was last told of a sound, by OpenAL's numbers. */
    public static final java.util.Map<Integer, float[]> TOLD = new java.util.TreeMap<>();
    public static int alGetError() { return 0; }
    public static void alGenSources(int[] all) { java.util.Arrays.fill(all, 1); }
    public static void alSourcei(int which, int what, int to) { TOLD.put(what, new float[] { to }); }
    public static void alSourcef(int which, int what, float to) { TOLD.put(what, new float[] { to }); }
    public static void alSourcefv(int which, int what, float[] to) { TOLD.put(what, to.clone()); }
}
