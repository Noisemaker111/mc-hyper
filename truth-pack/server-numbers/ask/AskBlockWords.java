import java.nio.file.*;
import java.util.*;
import net.minecraft.core.*;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.world.Container;
import net.minecraft.world.item.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;

/** What a block says when it is asked: how it lies when a structure is turned or mirrored, the signal it gives to each side, weak and
 *  strong, and what a comparator reads off it, empty and with something in it. An answer that says nothing (the same state, no
 *  signal) is left empty, so that a block that never says anything does not count as right. */
public class AskBlockWords {
    /** States of a block asked about. */
    static final int STATES = 96;

    static boolean has(Block b, String method) { return Vanilla.owner(b.getClass(), Block.class, method) != null; }

    static List<BlockState> states(Block b) {
        var all = b.getStateDefinition().getPossibleStates(); var out = new LinkedHashSet<BlockState>(List.of(b.defaultBlockState()));
        int step = all.size() <= STATES ? 1 : all.size() / STATES | 1;
        for (int i = 0; i < all.size(); i += step) out.add(all.get(i));
        return List.copyOf(out);
    }

    static String unless(String same, String said) { return said.equals(same) ? "" : said; }

    interface Asked { int to(Direction way); }
    static String sides(Asked of) {
        var out = new StringJoiner(" ");
        for (Direction way : Direction.values()) out.add("" + of.to(way));
        return unless("0 0 0 0 0 0", out.toString());
    }

    public static void main(String[] args) throws Exception {
        Vanilla.boot(Files.createTempDirectory(Path.of(System.getProperty("java.io.tmpdir")), "world"));
        Scene.open("block-words", args[0]);
        Scene.flat(4, 4);
        Scene.lights = false;
        BlockState stone = Blocks.STONE.defaultBlockState();
        Item[] things = { Items.STONE, Items.ENDER_PEARL, Items.DIAMOND_SWORD, Items.MUSIC_DISC_CAT, Items.MUSIC_DISC_PIGSTEP };
        for (Block b : BuiltInRegistries.BLOCK) {
            String name = Scene.name(b);
            boolean weak = has(b, "getSignal"), strong = has(b, "getDirectSignal"), read = has(b, "getAnalogOutputSignal");
            for (BlockState s : states(b)) {
                int id = Scene.id(s);
                if (has(b, "rotate")) {
                    var out = new StringJoiner(" ");
                    for (Rotation r : List.of(Rotation.CLOCKWISE_90, Rotation.CLOCKWISE_180, Rotation.COUNTERCLOCKWISE_90)) out.add("" + Scene.id(s.rotate(r)));
                    Scene.question("block-rotate/" + name, "" + id, unless(id + " " + id + " " + id, out.toString()));
                }
                if (has(b, "mirror")) Scene.question("block-mirror/" + name, "" + id, unless(id + " " + id, Scene.id(s.mirror(Mirror.LEFT_RIGHT)) + " " + Scene.id(s.mirror(Mirror.FRONT_BACK))));
                if (!weak && !strong && !read) continue;
                Scene scene = new Scene().put(0, -1, 0, stone).put(0, 0, 0, s);
                scene.lay();
                scene.tell();
                if (weak) Scene.question("block-getSignal/" + name, "", sides(way -> s.getSignal(Scene.level, Scene.MID, way)));
                if (strong) Scene.question("block-getDirectSignal/" + name, "", sides(way -> s.getDirectSignal(Scene.level, Scene.MID, way)));
                if (!read || !s.hasAnalogOutputSignal()) continue;
                Scene.question("block-getAnalogOutputSignal/" + name, "0 0 0", unless("0", "" + s.getAnalogOutputSignal(Scene.level, Scene.MID)));
                if (s != b.defaultBlockState() || !(Scene.level.getBlockEntity(Scene.MID) instanceof Container in)) continue;
                for (Item thing : things) for (int slots : new TreeSet<>(List.of(1, 2, (in.getContainerSize() + 1) / 2, in.getContainerSize()))) for (int count : new TreeSet<>(List.of(1, 7, 33, 64))) {
                    ItemStack held = new ItemStack(thing, count);
                    if (slots > in.getContainerSize() || count > in.getMaxStackSize(held)) continue;
                    boolean fits = true;
                    for (int i = 0; i < slots; i++) fits &= in.canPlaceItem(i, held);
                    if (!fits) continue;
                    for (int i = 0; i < in.getContainerSize(); i++) in.setItem(i, i < slots ? held.copy() : ItemStack.EMPTY);
                    Scene.question("block-getAnalogOutputSignal/" + name, slots + " " + BuiltInRegistries.ITEM.getId(thing) + " " + count, unless("0", "" + s.getAnalogOutputSignal(Scene.level, Scene.MID)));
                    // What putting it in changed (a jukebox holds a disc) is not part of the scene.
                    if (Scene.level.getBlockState(Scene.MID) != s) { scene.lay(); in = (Container) Scene.level.getBlockEntity(Scene.MID); }
                }
                for (int i = 0; i < in.getContainerSize(); i++) in.setItem(i, ItemStack.EMPTY);
            }
        }
        Scene.close("block-words");
        Runtime.getRuntime().halt(0);
    }
}
