import java.nio.file.*;
import java.util.*;
import net.minecraft.core.*;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.*;

/** What a block does when the block on one of its sides is another: whether it can stay, what shape it takes, what it does when it
 *  hears of it, when it has just been put there, and when the tick it asked for comes. Asked wherever vanilla lets it stand, and
 *  in the open air. An answer is the blocks that changed and the ticks that are waited for. */
public class AskBlockUpdates {
    /** States of a block, answers of a thing something came of, and answers nothing came of. */
    static final int STATES = 6, SOME = 40, NONE = 12, TRIED = 500;
    static BlockState air, stone, water;
    static final Map<String, Integer> some = new HashMap<>(), none = new HashMap<>(), tried = new HashMap<>();
    static final Map<String, Set<String>> cameOf = new HashMap<>();

    public static void main(String[] args) throws Exception {
        Vanilla.boot(Files.createTempDirectory(Path.of(System.getProperty("java.io.tmpdir")), "world"));
        Scene.open("block-updates", args[0]);
        Scene.flat(4, 4);
        air = Blocks.AIR.defaultBlockState(); stone = Blocks.STONE.defaultBlockState(); water = Blocks.WATER.defaultBlockState();
        for (Block b : BuiltInRegistries.BLOCK) {
            boolean shape = has(b, "updateShape"), stays = has(b, "canSurvive"), hears = has(b, "neighborChanged"), ticks = has(b, "tick"), placed = has(b, "onPlace");
            if (!shape && !stays && !hears && !ticks && !placed) continue;
            Scene.lights = b instanceof BushBlock || b instanceof FrostedIceBlock;
            for (BlockState s : states(b)) for (Scene.Laid at : stands(s)) {
                String name = Scene.name(b);
                try {
                    if (placed) ask(at.scene(), "block-onPlace/" + name, "", () -> s.onPlace(Scene.level, Scene.MID, air, false));
                    if (stays) survives(at.scene(), name, s);
                    if (ticks) for (int n = 0; n < 3; n++) {
                        long seed = Scene.seed(n);
                        ask(at.scene(), "block-tick/" + name, "" + seed, () -> { Scene.level.random.setSeed(seed); s.tick(Scene.level, Scene.MID, Scene.level.random); });
                    }
                    for (Direction side : Direction.values()) for (BlockState beside : besides(s)) {
                        Scene scene = at.scene().put(side.getStepX(), side.getStepY(), side.getStepZ(), beside);
                        BlockPos there = Scene.MID.relative(side);
                        String rest = side.get3DDataValue() + " " + Scene.id(beside);
                        if (shape) ask(scene, "block-updateShape/" + name, rest, () -> Scene.level.neighborShapeChanged(side, beside, Scene.MID, there, 3, 512));
                        if (hears) ask(scene, "block-neighborChanged/" + name, rest, () -> Scene.level.neighborChanged(Scene.MID, beside.getBlock(), there));
                        if (stays) survives(scene, name, s);
                    }
                } catch (Throwable e) { System.out.println("vanilla fails on " + s + ": " + e); Scene.clear(); }
            }
        }
        Scene.close("block-updates");
        Runtime.getRuntime().halt(0);
    }

    static boolean has(Block b, String method) { return Vanilla.owner(b.getClass(), Block.class, method) != null; }

    /** The usual state and some spread over the others. */
    static List<BlockState> states(Block b) {
        var all = b.getStateDefinition().getPossibleStates(); var out = new LinkedHashSet<BlockState>(List.of(b.defaultBlockState()));
        // An odd step, or every state picked would have the same of its last properties.
        int step = Math.max(1, all.size() / (STATES - 1)) | 1;
        for (int i = 0; i < all.size() && out.size() < STATES; i += step) out.add(all.get(i));
        return List.copyOf(out);
    }

    static List<BlockState> besides(BlockState s) {
        var out = new LinkedHashSet<BlockState>(List.of(air, stone, s, s.getBlock().defaultBlockState(), water, Blocks.REDSTONE_BLOCK.defaultBlockState(), Blocks.OAK_FENCE.defaultBlockState()));
        return List.copyOf(out);
    }

    /** Where it can stand, three places at most, and once with nothing to hold it. */
    static List<Scene.Laid> stands(BlockState s) throws Exception {
        var tried = new ArrayList<Scene.Laid>();
        BlockState jungle = Blocks.JUNGLE_LOG.defaultBlockState(), sand = Blocks.SAND.defaultBlockState();
        for (BlockState ground : AskRandomTicks.grounds()) tried.add(() -> new Scene().fill(-1, -1, -1, 1, -1, 1, ground).put(0, 0, 0, s));
        tried.add(() -> new Scene().fill(-1, -1, -1, 1, -1, 1, sand).put(1, -1, 0, water).put(0, 0, 0, s));
        tried.add(() -> new Scene().fill(-1, -1, -1, 1, -1, 1, sand).fill(-1, 0, -1, 1, 1, 1, water).put(0, 0, 0, s));
        for (Direction side : Direction.values()) for (BlockState hold : List.of(stone, jungle)) tried.add(() -> new Scene().put(side.getStepX(), side.getStepY(), side.getStepZ(), hold).put(0, 0, 0, s));
        var out = new ArrayList<Scene.Laid>();
        // The half beside it, for what is two blocks.
        if (s.hasProperty(BlockStateProperties.DOUBLE_BLOCK_HALF)) {
            boolean low = s.getValue(BlockStateProperties.DOUBLE_BLOCK_HALF) == DoubleBlockHalf.LOWER;
            BlockState other = s.setValue(BlockStateProperties.DOUBLE_BLOCK_HALF, low ? DoubleBlockHalf.UPPER : DoubleBlockHalf.LOWER);
            for (BlockState ground : List.of(Blocks.GRASS_BLOCK.defaultBlockState(), Blocks.FARMLAND.defaultBlockState())) out.add(() -> new Scene().fill(-1, low ? -1 : -2, -1, 1, low ? -1 : -2, 1, ground).put(0, 0, 0, s).put(0, low ? 1 : -1, 0, other));
        }
        if (s.hasProperty(BlockStateProperties.BED_PART)) {
            Direction to = BedBlock.getConnectedDirection(s);
            BlockState other = s.setValue(BlockStateProperties.BED_PART, s.getValue(BlockStateProperties.BED_PART) == BedPart.HEAD ? BedPart.FOOT : BedPart.HEAD);
            out.add(() -> new Scene().fill(-1, -1, -1, 1, -1, 1, stone).put(0, 0, 0, s).put(to.getStepX(), 0, to.getStepZ(), other));
        }
        int stood = 0;
        for (Scene.Laid at : tried) {
            if (stood >= 3) break;
            at.scene().lay();
            if (!s.canSurvive(Scene.level, Scene.MID)) continue;
            stood++;
            out.add(at);
        }
        out.add(() -> new Scene().put(0, 0, 0, s));
        return out;
    }

    static void survives(Scene scene, String name, BlockState s) throws Exception {
        String thing = "block-canSurvive/" + name;
        if (enough(thing)) return;
        scene.lay();
        keep(scene, thing, "", s.canSurvive(Scene.level, Scene.MID) ? "stays" : "");
    }

    static void ask(Scene scene, String thing, String rest, Runnable what) throws Exception {
        if (enough(thing)) return;
        scene.lay();
        Scene.level.random.setSeed(0);
        what.run();
        String came = Scene.changes(), waits = Scene.waits();
        keep(scene, thing, rest, came.isEmpty() ? waits : waits.isEmpty() ? came : came + " " + waits);
        Scene.putBack();
    }

    static boolean enough(String thing) { return tried.merge(thing, 1, Integer::sum) > TRIED || none.getOrDefault(thing, 0) >= NONE && some.getOrDefault(thing, 0) >= SOME * 3; }

    /** Writes a question down unless enough like it are; one with an answer not seen before is always kept. */
    static void keep(Scene scene, String thing, String rest, String answer) throws Exception {
        boolean is_new = cameOf.computeIfAbsent(thing, t -> new HashSet<>()).add(answer);
        int n = (answer.isEmpty() ? none : some).merge(thing, 1, Integer::sum);
        if (n > (answer.isEmpty() ? NONE : SOME) && !(is_new && n < SOME * 4)) return;
        scene.tell();
        Scene.question(thing, rest, answer);
    }
}
