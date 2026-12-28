import java.nio.file.*;
import java.util.*;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;

/** What a random tick does to every block state that takes them, on each ground it can stand on, dry and wet, open and
 *  covered, lit and dark, alone and among its own, with the level's dice at a known seed. */
public class AskRandomTicks {
    /** How many seeds of each outcome a scene keeps, and how many are tried for a rare one. */
    static final int KEEP = 3, TRIED = 600;

    static List<BlockState> grounds() {
        var out = new ArrayList<BlockState>();
        for (Block b : List.of(Blocks.STONE, Blocks.GRASS_BLOCK, Blocks.DIRT, Blocks.SAND, Blocks.SOUL_SAND, Blocks.END_STONE, Blocks.NETHERRACK, Blocks.WARPED_NYLIUM, Blocks.CRIMSON_NYLIUM, Blocks.MYCELIUM, Blocks.CLAY)) out.add(b.defaultBlockState());
        out.add(Blocks.FARMLAND.defaultBlockState());
        out.add(Blocks.FARMLAND.defaultBlockState().setValue(FarmBlock.MOISTURE, 7));
        return out;
    }

    public static void main(String[] args) throws Exception {
        Vanilla.boot(Files.createTempDirectory(Path.of(System.getProperty("java.io.tmpdir")), "world"));
        Scene.open("random-ticks", args[0]);
        var level = Scene.level;
        BlockState stone = Blocks.STONE.defaultBlockState(), water = Blocks.WATER.defaultBlockState(), glow = Blocks.GLOWSTONE.defaultBlockState(), dirt = Blocks.DIRT.defaultBlockState(), jungle = Blocks.JUNGLE_LOG.defaultBlockState();
        for (Block b : BuiltInRegistries.BLOCK) {
            if (Vanilla.owner(b.getClass(), Block.class, "randomTick") == null) continue;
            if (b == Blocks.NETHER_PORTAL) continue; // it may send a piglin through, which is a question about mobs
            var states = new ArrayList<BlockState>();
            for (BlockState s : b.getStateDefinition().getPossibleStates()) if (s.isRandomlyTicking()) states.add(s);
            // Of a block with very many states every nth stands for the rest.
            int every = Math.max(1, states.size() / 12);
            for (int i = 0; i < states.size(); i += every) {
                BlockState s = states.get(i);
                var scenes = new ArrayList<Scene>();
                int stood = 0;
                for (BlockState ground : grounds()) {
                    // A ground counts where vanilla lets the block stay on it; four are enough to tell them apart.
                    var bare = new Scene().fill(-3, -1, -3, 3, -1, 3, ground).put(0, 0, 0, s);
                    level.setBlock(Scene.MID.below(), ground, Scene.QUIET);
                    boolean stays = s.canSurvive(level, Scene.MID);
                    level.setBlock(Scene.MID.below(), Blocks.AIR.defaultBlockState(), Scene.QUIET);
                    if (!stays || stood >= 4) continue;
                    stood++;
                    scenes.add(bare);
                    if (stood > 1) continue;
                    scenes.add(new Scene().fill(-3, -1, -3, 3, -1, 3, ground).put(2, -1, 0, water).put(0, 0, 0, s)); // water in reach
                    scenes.add(new Scene().fill(-3, -1, -3, 3, -1, 3, ground).put(0, 0, 0, s).put(0, 1, 0, stone)); // covered
                    scenes.add(new Scene().fill(-3, -1, -3, 3, -1, 3, ground).fill(-2, 0, -2, 2, 2, 2, stone).put(0, 0, 0, s).put(0, 1, 0, Blocks.AIR.defaultBlockState())); // in the dark
                    scenes.add(new Scene().fill(-3, -1, -3, 3, -1, 3, ground).put(0, 0, 0, s).put(1, 0, 0, glow)); // by a lamp
                    scenes.add(new Scene().fill(-3, -1, -3, 3, -1, 3, ground).fill(-1, 0, -1, 1, 0, 1, s)); // among its own
                    scenes.add(new Scene().fill(-3, -1, -3, 3, -1, 3, ground).fill(0, 0, 0, 0, 2, 0, s)); // on its own
                }
                var dirts = new Scene().fill(-3, -3, -3, 3, 0, 3, dirt).put(0, 0, 0, s); // in the ground, dirt all round
                scenes.add(dirts);
                scenes.add(new Scene().fill(-2, 0, -2, 2, 0, 2, dirt).put(0, 0, 0, s).fill(-1, 1, -1, 1, 1, 1, water)); // under water
                for (var side : net.minecraft.core.Direction.values()) // hung from or leaning on a block
                    if (stood == 0) scenes.add(new Scene().put(side.getStepX(), side.getStepY(), side.getStepZ(), b instanceof CocoaBlock ? jungle : stone).put(0, 0, 0, s));
                if (b instanceof LiquidBlock) scenes.add(new Scene().fill(-3, -1, -3, 3, -1, 3, stone).fill(-3, 1, -3, 3, 3, 3, Blocks.OAK_PLANKS.defaultBlockState()).fill(-1, 1, -1, 1, 1, 1, Blocks.AIR.defaultBlockState()).put(0, 0, 0, s));
                if (b instanceof PointedDripstoneBlock) for (BlockState over : List.of(water, Blocks.LAVA.defaultBlockState()))
                    scenes.add(new Scene().put(0, 2, 0, over).put(0, 1, 0, Blocks.DRIPSTONE_BLOCK.defaultBlockState()).put(0, 0, 0, s).fill(-1, -5, -1, 1, -5, 1, stone).put(0, -4, 0, Blocks.CAULDRON.defaultBlockState()));
                if (b instanceof GrowingPlantHeadBlock || b instanceof VineBlock) scenes.add(new Scene().fill(-2, 2, -2, 2, 2, 2, stone).fill(-2, -2, -2, 2, -2, 2, stone).put(0, 0, 0, s));
                if (b instanceof KelpBlock) scenes.add(new Scene().fill(-2, -1, -2, 2, -1, 2, stone).fill(-2, 0, -2, 2, 4, 2, water).put(0, 0, 0, s));
                if (b instanceof ChangeOverTimeBlock<?>) for (Block near : List.of(Blocks.COPPER_BLOCK, Blocks.EXPOSED_COPPER, Blocks.WEATHERED_COPPER, Blocks.OXIDIZED_COPPER))
                    scenes.add(new Scene().put(0, 0, 0, s).put(2, 0, 0, near.defaultBlockState()).put(0, 1, 1, near.defaultBlockState()));
                var seen = new HashSet<String>();
                for (Scene scene : scenes) if (seen.add(scene.key())) ask(scene, b, s);
            }
        }
        Scene.close("random-ticks");
        Runtime.getRuntime().halt(0);
    }

    static void ask(Scene scene, Block b, BlockState s) throws Exception {
        scene.lay();
        scene.tell();
        // Seeds by what came of them: a rare outcome is worth as much as the usual one.
        var outcomes = new HashMap<String, Integer>();
        int kept = 0;
        for (int n = 0; n < TRIED && kept < 12; n++) {
            long seed = Scene.seed(n);
            Scene.level.random.setSeed(seed);
            s.randomTick(Scene.level, Scene.MID, Scene.level.random);
            String came = Scene.changes();
            if (!came.isEmpty() || n == 0) Scene.putBack();
            String kind = came.isEmpty() ? "" : "some";
            int times = outcomes.merge(kind, 1, Integer::sum);
            if (times <= (kind.isEmpty() ? KEEP : KEEP * 2)) { Scene.question("block-randomTick/" + Scene.name(b), Scene.id(s) + " " + seed, came); kept++; }
            if (outcomes.size() == 1 && n > 150 && kept < 4 || n > 250 && kept >= 5) break;
        }
    }
}
