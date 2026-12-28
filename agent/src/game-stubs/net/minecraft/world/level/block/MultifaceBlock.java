// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.block;

public class MultifaceBlock extends Block {
    public static boolean hasFace(net.minecraft.world.level.block.state.BlockState s, net.minecraft.core.Direction d) { return false; }
    public static boolean canAttachTo(net.minecraft.world.level.BlockGetter l, net.minecraft.core.Direction d, net.minecraft.core.BlockPos p, net.minecraft.world.level.block.state.BlockState s) { return false; }
}
