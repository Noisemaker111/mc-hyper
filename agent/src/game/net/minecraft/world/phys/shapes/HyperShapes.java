// Whether two plain boxes overlap, without building the merged grid the game builds for any two shapes.
package net.minecraft.world.phys.shapes;

import mchyper.bridge.Around;
import net.minecraft.core.Direction;

final class HyperShapes {
    private HyperShapes() {}

    private static final Direction.Axis[] AXES = Direction.Axis.values();

    /** 1 or 0, what {@code joinIsNotEmpty(a, b, AND)} answers; -1 when the game must work it out: another operation, a shape of more than one box, boxes that barely touch. */
    static int overlap(VoxelShape a, VoxelShape b, BooleanOp op) {
        if (op != BooleanOp.AND || !Around.OVERLAP.on() || !one(a) || !one(b)) return -1;
        int answer = 1;
        for (Direction.Axis x : AXES) {
            double lo = a.get(x, 0), hi = a.get(x, 1), low = b.get(x, 0), high = b.get(x, 1);
            if (hi < low - 1e-7 || high < lo - 1e-7) { answer = 0; break; }
            if (!(Math.min(hi, high) - Math.max(lo, low) > 1e-6)) answer = -1;
        }
        if (answer >= 0 && Around.OVERLAP.sample()) {
            boolean want = Shapes.mchyper$join(a, b, op);
            Around.OVERLAP.verified();
            if (want != (answer == 1)) { Around.OVERLAP.mismatch(a + " and " + b + ": the game says " + want); return want ? 1 : 0; }
        }
        return answer;
    }

    private static boolean one(VoxelShape s) { DiscreteVoxelShape d = s.shape; return d.getXSize() == 1 && d.getYSize() == 1 && d.getZSize() == 1 && !d.isEmpty(); }
}
