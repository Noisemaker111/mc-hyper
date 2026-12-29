import java.nio.file.*;
import net.minecraft.core.*;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;

/** The value a neighbour update returns before the level applies it. A state
 * returned unchanged is a real answer even when the level has no edits to report. */
final class AskShapeReturns {
    public static void main(String[] args) throws Exception {
        Vanilla.boot(Files.createTempDirectory(Path.of(System.getProperty("java.io.tmpdir")), "world"));
        Scene.open("shape-returns", args[0]);
        Scene.flat(3, 3);
        for (Block b : BuiltInRegistries.BLOCK) {
            boolean shape = AskBlockUpdates.has(b, "updateShape");
            boolean stays = AskBlockUpdates.has(b, "canSurvive");
            if (!shape && !stays) continue;
            BlockState state = b.defaultBlockState();
            Scene.lights = b instanceof BushBlock;
            for (Block around : new Block[] {Blocks.AIR, Blocks.STONE}) {
                var scene = new Scene();
                for (Direction d : Direction.values()) scene.put(d.getStepX(), d.getStepY(), d.getStepZ(), around.defaultBlockState());
                scene.put(0, 0, 0, state).lay();
                if (stays) Scene.question("block-canSurvive/" + Scene.name(b), "result", "survives=" + state.canSurvive(Scene.level, Scene.MID));
                if (shape) for (Direction d : Direction.values()) {
                    BlockPos beside = Scene.MID.relative(d);
                    var other = Scene.level.getBlockState(beside);
                    Scene.level.random.setSeed(0);
                    var result = state.updateShape(d, other, Scene.level, Scene.MID, beside);
                    String waits = Scene.waits();
                    Scene.question("block-updateShape/" + Scene.name(b), d.get3DDataValue() + " " + Scene.id(other) + " result",
                        "state=" + Scene.id(result) + (waits.isEmpty() ? "" : " " + waits));
                    Scene.putBack();
                }
            }
        }
        Scene.close("shape-returns");
        Runtime.getRuntime().halt(0);
    }
}
