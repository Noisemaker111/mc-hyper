// Added by patch/ClimatePatch to the game's search tree: where its flat copy lives, so it lasts exactly as long as the tree.
package mchyper.bridge;

public interface ClimateHolder {
    Object mchyper$flat();
    void mchyper$flat(Object flat);
}
