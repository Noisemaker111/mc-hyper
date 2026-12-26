// Compile-time shape of the game's class; never packed.
package net.minecraft.world.phys.shapes;

public abstract class VoxelShape {
    protected final DiscreteVoxelShape shape = null;
    public boolean isEmpty() { return false; }
    protected double get(net.minecraft.core.Direction.Axis a, int i) { return 0; }
}
