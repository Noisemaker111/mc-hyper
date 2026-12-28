// Which advancements a player can see: told of every change of what is done (patch/SightPatch), for src/game/.../HyperSight.
package mchyper.bridge;

public final class Sights {
    private Sights() {}

    public static final Around.Part PART = new Around.Part("entity-tick.advancement-sight");

    /** Hung on an advancement's progress and on each of its criteria. */
    public interface Watch { void changed(); }

    /** Goes up when an advancement gets a child: trees looked at before are then other trees. */
    public static volatile int grown;

    public static void changed(Object watch) { if (watch != null) ((Watch) watch).changed(); }

    public static void grew() { grown++; }
}
