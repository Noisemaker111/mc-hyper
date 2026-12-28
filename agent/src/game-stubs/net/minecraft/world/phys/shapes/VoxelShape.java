// Compile-time shape of the game's class; never packed.
package net.minecraft.world.phys.shapes;

public abstract class VoxelShape {
    protected final DiscreteVoxelShape shape = null;
    public boolean isEmpty() { return false; }
    public VoxelShape move(double x, double y, double z) { return null; }
    public double max(net.minecraft.core.Direction.Axis a) { return 0; }
    protected double get(net.minecraft.core.Direction.Axis a, int i) { return 0; }
}
