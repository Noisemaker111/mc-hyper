// Compile-time shape of the game's class; never packed.
package net.minecraft.world.phys.shapes;

/** The mchyper member is added by patch/AroundPatch. */
public final class Shapes {
    public static VoxelShape block() { return null; }
    public static VoxelShape create(net.minecraft.world.phys.AABB b) { return null; }
    public static boolean joinIsNotEmpty(VoxelShape a, VoxelShape b, BooleanOp op) { return false; }
    public static boolean mchyper$join(VoxelShape a, VoxelShape b, BooleanOp op) { return false; }
}
