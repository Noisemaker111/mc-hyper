// Compile-time shape of the game's class; never packed.
package net.minecraft.world.entity.ai.goal;
/** The mchyper members are added by patch/GoalPatch. */
public class WrappedGoal extends Goal {
    public Object mchyper$walk;
    public int mchyper$bit;
    public boolean canUse() { return false; }
    public boolean canBeReplacedBy(WrappedGoal g) { return false; }
    public void start() { }
    public void stop() { }
    public boolean isRunning() { return false; }
    public int getPriority() { return 0; }
    public Goal getGoal() { return null; }
}
