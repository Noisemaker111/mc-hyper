// Where water flows to (patch/SpreadPatch, src/game/.../HyperSpread).
package mchyper.bridge;

public final class Spreads {
    private Spreads() {}

    /** Where it flows to, what a block of it becomes, and whether it lies still. */
    public static final Around.Part PART = new Around.Part("fluid-random-tick.water-spread"), NEXT = new Around.Part("fluid-random-tick.water-next"), STILL = new Around.Part("fluid-random-tick.still-water");

    /** What a block is to flowing water, from the game's own code; without it no kind of block says so. */
    public interface Water { int of(Object state); }

    /** A block only the game can judge: neither an empty shape nor a whole cube. */
    public static final int ASK = 0;
    public static volatile Water water;
}
