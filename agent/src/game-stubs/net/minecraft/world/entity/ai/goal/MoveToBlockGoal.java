// Compile-time shape of the game's class; never packed.
package net.minecraft.world.entity.ai.goal;
/** patch/GoalPatch makes the search's reach visible. */
public abstract class MoveToBlockGoal extends Goal {
    protected final net.minecraft.world.entity.PathfinderMob mob = null;
    public final int searchRange = hashCode(), verticalSearchRange = hashCode();
    protected int verticalSearchStart;
    protected net.minecraft.core.BlockPos blockPos;
    protected abstract boolean isValidTarget(net.minecraft.world.level.LevelReader l, net.minecraft.core.BlockPos p);
}
