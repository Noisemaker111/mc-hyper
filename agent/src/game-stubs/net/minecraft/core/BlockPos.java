// Compile-time shape of the game's class; never packed.
package net.minecraft.core;

public class BlockPos {
    public BlockPos(int x, int y, int z) { }
    public int getX() { return 0; }
    public int getY() { return 0; }
    public int getZ() { return 0; }
    public static class MutableBlockPos extends BlockPos {
        public MutableBlockPos() { super(0, 0, 0); }
        public MutableBlockPos set(int x, int y, int z) { return this; }
    }
}
