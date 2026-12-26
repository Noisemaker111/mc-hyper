// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.pathfinder;

public class Node {
    public final int x, y, z;
    public int heapIdx;
    public float g, h, f, walkedDistance, costMalus;
    public Node cameFrom;
    public boolean closed;
    public PathType type;
    public Node(int x, int y, int z) { this.x = x; this.y = y; this.z = z; }
}
