// Compile-time shape of the game's class; never packed.
package net.minecraft.core;

public class BlockPos {
    public BlockPos(int x, int y, int z) { }
    public static class MutableBlockPos extends BlockPos {
        public MutableBlockPos() { super(0, 0, 0); }
        public MutableBlockPos set(int x, int y, int z) { return this; }
    }
}
