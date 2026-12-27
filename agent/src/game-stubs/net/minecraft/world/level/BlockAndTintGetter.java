// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level;

public interface BlockAndTintGetter extends BlockGetter {
    default net.minecraft.world.level.lighting.LevelLightEngine getLightEngine() { return null; }
    default int getRawBrightness(net.minecraft.core.BlockPos p, int less) { return 0; }
}
