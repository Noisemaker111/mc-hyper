// What patch/ClimatePatch adds to the biome search tree's node classes, so the bridge can copy a tree without naming the game's classes.
package mchyper.bridge;

public interface ClimateNode {
    /** The node's box: its parameters, each a ClimateParam. */
    Object[] mchyper$params();
    /** A proved inner node's children in the order stock visits them, else null. */
    Object[] mchyper$children();
    /** "S" or "L" plus the search method a proved inner node or leaf overrides; null when this node's class was not proved. */
    String mchyper$kind();
    /** "distance method|search method|square method" as proved on the node base class. */
    String mchyper$names();
    int mchyper$id();
    void mchyper$id(int id);
}
