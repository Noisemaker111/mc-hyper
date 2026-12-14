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
    /** Pass 2 (TrackStore): the entity the entry's position is read through, its x and z read from a position object, the
     *  entry's watcher set object and the player's key in it. Throw when the shape did not prove them. */
    Object entity(Object te);
    double vx(Object pos);
    double vz(Object pos);
    Object seenSet(Object te);
    Object seenKey(Object player);
    /** The stock per-pair update, called exactly as the original call site did. */
    void update(Object te, Object player);
    /** Residual mode (the out-of-range path runs more than a removal, e.g. mods' hooks): skipped pairs run {@link #far}. */
    boolean residual();
    /** The stock update with only its range compare fixed to out of range (TrackShape.FAR); exact for a pair stock finds out of range. */
    void far(Object te, Object player);
    /** Stock's own range compare on this pair, evaluated as stock does (shadow check of a pair the mask sent to far). */
    boolean inRange(Object te, Object player);
}
