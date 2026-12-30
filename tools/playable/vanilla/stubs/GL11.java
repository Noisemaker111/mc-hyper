package org.lwjgl.opengl;
public class GL11 {
    public static int glGetInteger(int what) { return 16384; }
    public static int glGetTexLevelParameteri(int a, int b, int c) { return 16384; }
    public static void glClearColor(float r, float g, float b, float a) {}
    /** The part of the window drawn in, from its lower left, while drawing is held to one. */
    public static int[] only;
    public static void glScissor(int x, int y, int wide, int high) { only = new int[] { x, y, wide, high }; }
    /** Whether what is drawn is mixed with what is there, and by which two rules. */
    public static boolean mixed;
    public static int from = 770, to = 771;
    public static void glEnable(int what) { if (what == 3042) mixed = true; }
    public static void glDisable(int what) { if (what == 3089) only = null; if (what == 3042) mixed = false; }
    public static void glDepthMask(boolean on) {}
    public static void glDepthFunc(int what) {}
    public static void glBlendFunc(int f, int t) { from = f; to = t; }
    public static void glPolygonOffset(float a, float b) {}
    public static void glColorMask(boolean r, boolean g, boolean b, boolean a) {}
    public static void glClear(int what) {}
    public static void glBindTexture(int kind, int which) {}
    public static void glTexParameteri(int kind, int what, int to) {}
    public static void glTexParameterf(int kind, int what, float to) {}
    public static int glGenTextures() { return 0; }
    /** Where in the picture handed over the next piece is read from: how wide it is, and the rows and pixels before the piece. */
    private static int wideFrom, rowsBefore, pixelsBefore;
    public static void glPixelStorei(int what, int to) { if (what == 3314) wideFrom = to; if (what == 3315) rowsBefore = to; if (what == 3316) pixelsBefore = to; }
    /** The texture on the card, level by level, for whoever wants to know: null when nobody does. */
    public static byte[][] card;
    public static int cardWide;
    public static void glTexImage2D(int kind, int level, int in, int wide, int high, int edge, int out, int type, java.nio.IntBuffer from) {}
    public static void glTexSubImage2D(int kind, int level, int x, int y, int wide, int high, int out, int type, long from) {
        if (card == null) return;
        for (int j = 0; j < high; j++) for (int i = 0; i < wide * 4; i++)
            card[level][((y + j) * (cardWide >> level) + x) * 4 + i] = org.lwjgl.system.MemoryUtil.memGetByte(from + ((long) (rowsBefore + j) * (wideFrom == 0 ? wide : wideFrom) + pixelsBefore) * 4 + i);
    }
}
