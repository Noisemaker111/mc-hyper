// A block with a full cube on each of its six sides shows nothing, and most blocks of a chunk section are such. The mesher asks the model of each for every quad
// of every side, to drop them one by one; here six looks around it settle that. What draws anything is drawn by the game's or Sodium's own code.
package net.minecraft.client.resources.model;

import java.util.List;
import mchyper.bridge.Meshes;
import net.minecraft.core.*;
import net.minecraft.util.random.WeightedEntry;
import net.minecraft.world.level.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.phys.shapes.Shapes;

/** One for each renderer, which one thread uses at a time. */
public final class HyperMesh {
    public static final int DRAW = 0, SKIP = 1, CHECK = 2;
    /** One in so many blocks passed over is drawn all the same, to see that nothing comes of it; and so are this many to begin with. */
    private static final int EVERY = 64;
    private static final Direction[] SIDES = Direction.values();

    /** Whether all a model has is drawn on one of its sides, by the model a state had when it was asked: new resources bring new models. */
    private static final class Sides {
        final Object model;
        final boolean only;
        Sides(Object model, boolean only) { this.model = model; this.only = only; }
    }

    private final BlockPos.MutableBlockPos at = new BlockPos.MutableBlockPos();
    private int passed;
    /** Set by the renderer for each quad it is about to draw. */
    public boolean drew;

    public static HyperMesh of(HyperMesh kept) { return kept != null ? kept : new HyperMesh(); }

    public int turn(BlockAndTintGetter level, BakedModel model, BlockState state, BlockPos p) {
        if (!Meshes.PART.on() || !full(state)) return DRAW;
        int x = p.getX(), y = p.getY(), z = p.getZ();
        if (!full(level.getBlockState(at.set(x, y + 1, z))) || !full(level.getBlockState(at.set(x - 1, y, z))) || !full(level.getBlockState(at.set(x + 1, y, z)))
            || !full(level.getBlockState(at.set(x, y, z - 1))) || !full(level.getBlockState(at.set(x, y, z + 1))) || !full(level.getBlockState(at.set(x, y - 1, z)))) return DRAW;
        Object known = state.mchyper$sides;
        if (!(known instanceof Sides) || ((Sides) known).model != model) state.mchyper$sides = known = new Sides(model, sides(model));
        if (!((Sides) known).only) return DRAW;
        if (++passed > EVERY && passed % EVERY != 0) return SKIP;
        Meshes.PART.count(passed > EVERY ? EVERY : 1);
        drew = false;
        return CHECK;
    }

    /** A block passed over was drawn after all. */
    public void checked(BlockState state) {
        Meshes.PART.verified();
        if (drew) Meshes.PART.mismatch(state + " is drawn between six full blocks");
    }

    /** Whether a block hides, and has, a whole side on all six, wherever it is. */
    private static boolean full(BlockState s) {
        byte is = s.mchyper$full;
        return is == 1 || is == 0 && learn(s);
    }

    private static boolean learn(BlockState s) {
        boolean full = s.canOcclude() && !s.getBlock().hasDynamicShape();
        for (Direction d : SIDES) full = full && s.getFaceOcclusionShape(EmptyBlockGetter.INSTANCE, BlockPos.ZERO, d) == Shapes.block();
        s.mchyper$full = (byte) (full ? 1 : 2);
        return full;
    }

    /** The game's own plain model without a quad that belongs to no side, or its random choice among such; any other kind of model may draw what it likes. */
    private static boolean sides(BakedModel m) {
        if (m.getClass() == SimpleBakedModel.class) return ((SimpleBakedModel) m).unculledFaces.isEmpty();
        if (m.getClass() != WeightedBakedModel.class) return false;
        List<WeightedEntry.Wrapper<BakedModel>> all = ((WeightedBakedModel) m).list;
        for (WeightedEntry.Wrapper<BakedModel> one : all) if (!sides(one.data())) return false;
        return true;
    }
}
