// What a mod may do in the surface step; the test puts one of the nested classes in the place of this one.
package lanes;

import java.util.*;

public class Mods {
    public static void hook(int x) { }

    static class Box { int n; final Map<Integer, Integer> seen = new HashMap<Integer, Integer>(); void add(int x) { n += x; seen.put(x, n); } }

    public static class Own { public static void hook(int x) { Box b = new Box(); b.add(x); b.n = 0; } }
    public static class PerThread {
        static final ThreadLocal<Box> BOX = ThreadLocal.withInitial(Box::new);
        public static void hook(int x) { BOX.get().add(x); }
    }
    public static class Counts { static int n; public static void hook(int x) { n += x; } }
    public static class Remembers { static final Map<Integer, Integer> SEEN = new HashMap<Integer, Integer>(); public static void hook(int x) { SEEN.put(x, x); } }
    public static class Draws { static final Random DICE = new Random(1); public static void hook(int x) { DICE.nextInt(x); } }
    public static class Looks { public static void hook(int x) { LEVEL.getChunk(x + 1, 0); } }
    static final net.minecraft.world.level.LevelReader LEVEL = (x, z) -> null;
    public static class Keeps { static final Box BOX = new Box(); public static void hook(int x) { new Box().add(x); BOX.add(x); } }
}
