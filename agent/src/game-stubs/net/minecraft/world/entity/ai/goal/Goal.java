// Compile-time shape of the game's class; never packed.
package net.minecraft.world.entity.ai.goal;
/** The mchyper members are added, and the flags made visible, by patch/GoalPatch. */
public abstract class Goal {
    public enum Flag { MOVE, LOOK, JUMP, TARGET }
    public final java.util.EnumSet<Flag> flags = null;
    public Object mchyper$in;
    public boolean mchyper$live;
    public abstract boolean canUse();
    public boolean canContinueToUse() { return false; }
    public boolean requiresUpdateEveryTick() { return false; }
    public void tick() { }
    public void setFlags(java.util.EnumSet<Flag> f) { }
    public java.util.EnumSet<Flag> getFlags() { return null; }
}
