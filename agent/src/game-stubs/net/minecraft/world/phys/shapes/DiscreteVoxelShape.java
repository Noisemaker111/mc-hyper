// Compile-time shape of the game's class; never packed.
package net.minecraft.world.phys.shapes;

public abstract class DiscreteVoxelShape {
    public int getXSize() { return 0; }
    public int getYSize() { return 0; }
    public int getZSize() { return 0; }
    public boolean isEmpty() { return false; }
}
