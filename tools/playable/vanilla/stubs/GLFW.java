package org.lwjgl.glfw;
public class GLFW {
    public static double glfwGetTime() { return System.nanoTime() / 1e9; }
    /** The keys held down. */
    public static final java.util.Set<Integer> DOWN = new java.util.HashSet<>();
    public static int glfwGetKey(long window, int key) { return DOWN.contains(key) ? 1 : 0; }
    public static boolean glfwWindowShouldClose(long window) { return false; }
    public static long glfwGetWindowMonitor(long window) { return 0; }
    public static long glfwGetPrimaryMonitor() { return 0; }
    /** A key's own letter, as a keyboard with American letters gives it. */
    public static String glfwGetKeyName(int key, int code) { return key > 32 && key < 97 ? String.valueOf((char) key).toLowerCase() : null; }
    public static void glfwSetWindowTitle(long window, CharSequence title) {}
}
