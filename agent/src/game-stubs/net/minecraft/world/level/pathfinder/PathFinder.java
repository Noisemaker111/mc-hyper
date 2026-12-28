// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.pathfinder;

import java.util.Map;
import net.minecraft.core.BlockPos;
import net.minecraft.util.profiling.ProfilerFiller;

/** Its members are made public, and the mchyper one added, by patch/PathPatch. */
public class PathFinder {
    public final int maxVisitedNodes = hashCode();
    public final NodeEvaluator nodeEvaluator = null;
    public Path mchyper$open$reconstructPath(Node end, BlockPos to, boolean reached) { return null; }
    public Path mchyper$path(ProfilerFiller p, Node start, Map<Target, BlockPos> to, float range, int reach, float times) { return null; }
}
