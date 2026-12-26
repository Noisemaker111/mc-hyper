// Creatures' brains: what the class beside the game's Brain (src/game/.../HyperMind) needs from the drop-in.
package mchyper.bridge;

public final class Minds {
    private Minds() {}

    public static final Around.Part PART = new Around.Part("entity-tick.brain");

    /** In place of a brain where one behaviour serves several: nobody follows its status. */
    public static final Object SHARED = new Object();

    /** Told by the patched game of every change of what the walk reads. */
    public interface Watch {
        void status(int row, Object status);
        void put(Object type, Object value);
    }

    public static void status(Object mind, int row, Object status) { if (mind instanceof Watch) ((Watch) mind).status(row, status); }

    public static void put(Object mind, Object type, Object value) { if (mind != null) ((Watch) mind).put(type, value); }
}
