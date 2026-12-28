// Compile-time shape of the game's class; never packed.
package net.minecraft.core;

public class BlockPos {
    public static final BlockPos ZERO = null;
    public BlockPos(int x, int y, int z) { }
    public int getX() { return 0; }
    public int getY() { return 0; }
    public int getZ() { return 0; }
    public BlockPos immutable() { return this; }
    public BlockPos relative(Direction d) { return this; }
    public static java.util.stream.Stream<BlockPos> betweenClosedStream(net.minecraft.world.phys.AABB b) { return null; }
    public static class MutableBlockPos extends BlockPos {
        public MutableBlockPos() { super(0, 0, 0); }
        public MutableBlockPos set(int x, int y, int z) { return this; }
        public MutableBlockPos setX(int x) { return this; }
        public MutableBlockPos setY(int y) { return this; }
        public MutableBlockPos setZ(int z) { return this; }
    }
}
