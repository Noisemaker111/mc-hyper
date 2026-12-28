// What creatures' goals share with the game's patched code (patch/GoalPatch): the parts, each on only when all the game's code it stands in for is the game's own.
package mchyper.bridge;

public final class Goals {
    private Goals() {}

    public static final Around.Part JUMP = new Around.Part("entity-tick.long-jump"), BLOCKS = new Around.Part("entity-tick.block-search"),
        TARGET = new Around.Part("entity-tick.target-search"), SIGHT = new Around.Part("entity-tick.line-of-sight");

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
