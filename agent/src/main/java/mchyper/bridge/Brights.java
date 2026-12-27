// Whether a place is at least so bright (patch/BrightPatch): code that only compares a place's light with a number does not need both of its lights read.
package mchyper.bridge;

public final class Brights {
    private Brights() {}

    public static final Around.Part PART = new Around.Part("block-tick.light-compare");

    /** Answers for the game's own levels (src/game/.../HyperBright); null until they are there. */
    public interface Asker {
        /** 15 when the light at a place, the sky's lessened by {@code less} (or as the time of day has it, for Integer.MIN_VALUE), is at least {@code want}, 0 when it is not, -1 when the game must say. */
        int atLeast(Object level, Object pos, int less, int want);
    }

    public static volatile Asker asker;

    /** Called in place of the game's by any class that compares the answer with a number: the comparison comes out as with the light itself. */
    public static int atLeast(Object level, Object pos, int less, int want) {
        Asker a = asker;
        return a == null ? -1 : a.atLeast(level, pos, less, want);
    }
}
