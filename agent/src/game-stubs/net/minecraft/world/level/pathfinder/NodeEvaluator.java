// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.pathfinder;

public abstract class NodeEvaluator {
    protected PathfindingContext currentContext;
    protected net.minecraft.world.entity.Mob mob;
    protected int entityWidth, entityHeight, entityDepth;
    public boolean canPassDoors() { return false; }
    public boolean canOpenDoors() { return false; }
    public boolean canFloat() { return false; }
    public boolean canWalkOverFences() { return false; }
}
