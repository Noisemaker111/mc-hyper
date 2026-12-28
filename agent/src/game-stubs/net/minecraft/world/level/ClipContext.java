// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level;

public class ClipContext {
    public enum Block { COLLIDER }
    public enum Fluid { NONE }
    public ClipContext(net.minecraft.world.phys.Vec3 from, net.minecraft.world.phys.Vec3 to, Block b, Fluid f, net.minecraft.world.entity.Entity e) { }
}
