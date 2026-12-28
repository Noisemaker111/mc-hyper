// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.block;

import net.minecraft.core.*;
import net.minecraft.world.level.*;
import net.minecraft.world.level.block.state.BlockState;

/** patch/LandPatch opens the config. */
public class MultifaceSpreader {
    public SpreadConfig config;
    public java.util.Optional<SpreadPos> spreadToFace(LevelAccessor l, SpreadPos p, boolean later) { return null; }
    public interface SpreadConfig {
        boolean canSpreadInto(BlockGetter l, BlockPos p, SpreadPos to);
        boolean canSpreadFrom(BlockState s, Direction d);
        boolean hasFace(BlockState s, Direction d);
        boolean isOtherBlockValidAsSource(BlockState s);
        SpreadType[] getSpreadTypes();
    }
    public static abstract class DefaultSpreaderConfig implements SpreadConfig { protected MultifaceBlock block; }
    public static final class SpreadPos { }
    public enum SpreadType { SAME_POSITION, SAME_PLANE, WRAP_AROUND; public SpreadPos getSpreadPos(BlockPos p, Direction to, Direction side) { return null; } }
}
