// Leaves working out how far the next log is (patch/LeafPatch, src/game/.../HyperLeaves), and neighbours told of a change at once (HyperUpdates).
package mchyper.bridge;

public final class Leaves {
    private Leaves() {}

    public static final Around.Part PART = new Around.Part("block-tick.leaf-distance"), TOLD = new Around.Part("block-tick.neighbour-updates");
    /** Whether a level looks a block up by asking its chunk and does nothing else, no mod's hook either. */
    public static volatile boolean plain;
}
