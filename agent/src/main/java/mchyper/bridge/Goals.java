// What creatures' goals share with the game's patched code (patch/GoalPatch): the parts, and what the goals tell of themselves.
package mchyper.bridge;

import java.util.*;

public final class Goals {
    private Goals() {}

    public static final Around.Part WALK = new Around.Part("entity-tick.goals"), JUMP = new Around.Part("entity-tick.long-jump"), BLOCKS = new Around.Part("entity-tick.block-search"),
        TARGET = new Around.Part("entity-tick.target-search"), SIGHT = new Around.Part("entity-tick.line-of-sight");

    /** What one goal selector knows of its goals (src/game/.../HyperGoals), kept true by the calls below. */
    public abstract static class Watch {
        /** A bit for each goal that runs, and whether a goal's flags may have changed since they were read. */
        public long running;
        public boolean reflag = true;
    }

    /** Makes the set a selector keeps its goals in tell of every change; set by HyperGoals as it is initialised. */
    public static volatile java.util.function.Function<Set<?>, Set<?>> sets;

    /** Run as the selector's class is initialised, before there is a selector. */
    public static void begin(Class<?> selector) {
        try { Class.forName(selector.getName().replace("GoalSelector", "HyperGoals"), true, selector.getClassLoader()); } catch (Throwable t) { WALK.refuse("HyperGoals: " + t); }
    }

    @SuppressWarnings({"unchecked", "rawtypes"})
    public static Set kept(Set fresh) { java.util.function.Function<Set<?>, Set<?>> f = sets; return f == null ? fresh : f.apply(fresh); }

    public static void ran(Object walk, int bit, boolean on) {
        if (walk == null) return;
        Watch w = (Watch) walk;
        if (on) w.running |= 1L << bit; else w.running &= ~(1L << bit);
    }

    public static void reflag(Object walk) { if (walk != null) ((Watch) walk).reflag = true; }

    /** Whether {@code c} leaves the method as {@code root} has it; no when it cannot be said. */
    public static boolean plain(Class<?> c, Class<?> root, String name, Class<?>... args) {
        try {
            for (; c != root; c = c.getSuperclass()) {
                if (c == null) return false;
                try { c.getDeclaredMethod(name, args); return false; } catch (NoSuchMethodException inherited) { }
            }
            return true;
        } catch (Throwable unknown) { return false; }
    }
}
