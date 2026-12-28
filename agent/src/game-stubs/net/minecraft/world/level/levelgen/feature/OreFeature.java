// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.levelgen.feature;

import net.minecraft.core.BlockPos;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.levelgen.feature.configurations.OreConfiguration;

public class OreFeature {
    public static boolean canPlaceOre(BlockState s, java.util.function.Function<BlockPos, BlockState> look, net.minecraft.util.RandomSource r, OreConfiguration c, OreConfiguration.TargetBlockState k, BlockPos.MutableBlockPos p) { return false; }
}
