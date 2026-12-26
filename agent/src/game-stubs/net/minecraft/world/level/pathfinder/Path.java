// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.pathfinder;

public class Path {
    public int getNodeCount() { return 0; }
    public Node getNode(int i) { return null; }
    public float getDistToTarget() { return 0; }
    public net.minecraft.core.BlockPos getTarget() { return null; }
    public boolean canReach() { return false; }
}
