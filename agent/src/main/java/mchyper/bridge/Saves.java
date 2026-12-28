// Whether a chunk section's blocks and biomes become tags for a save without the game's codecs (patch/SavePatch, src/game/.../HyperSave).
package mchyper.bridge;

public final class Saves {
    private Saves() {}

    public static final Around.Part PART = new Around.Part("world-io-nbt.section-tags");
}
