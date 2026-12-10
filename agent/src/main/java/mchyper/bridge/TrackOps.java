// Accessors for one tracker class, implemented by a hidden class generated from its own bytecode (TrackShape.generate); boot-defined from .bin so every game loader resolves it.
package mchyper.bridge;

public interface TrackOps {
    /** Entity coordinates the stock range compare reads, for tracker entry te. */
    double ex(Object te);
    double ez(Object te);
    /** Player coordinates the stock range compare reads. */
    double px(Object player);
    double pz(Object player);
    /** The player-only bound B with stock's range = min(A, B) (or B): never smaller than what stock compares against. */
    int range(Object te, Object player);
    /** The one object {@link #range} reads through te (for example its outer instance); entries with another owner run stock. */
    Object owner(Object te);
    /** Whether the out-of-range path of the stock update would remove something (the player is in te's watcher set). */
    boolean seen(Object te, Object player);
    /** The stock per-pair update, called exactly as the original call site did. */
    void update(Object te, Object player);
}
