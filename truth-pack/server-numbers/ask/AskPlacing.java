import com.mojang.authlib.GameProfile;
import io.netty.channel.embedded.EmbeddedChannel;
import java.nio.file.*;
import java.util.*;
import net.minecraft.core.*;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.Connection;
import net.minecraft.network.protocol.PacketFlow;
import net.minecraft.server.level.ClientInformation;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.server.network.CommonListenerCookie;
import net.minecraft.server.network.ServerGamePacketListenerImpl;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.item.ItemEntity;
import net.minecraft.world.item.*;
import net.minecraft.world.level.GameType;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.*;
import net.minecraft.world.phys.*;

/** What a click with a thing in hand does: every item a player can put down, against every face, looking every way, on what holds it
 *  and on what does not, into grass, snow, water and more of itself; and every tool on what it works. The click goes in where a player's
 *  does. An answer is the blocks that changed, the ticks then waited for, and what is left in the hand. */
public class AskPlacing {
    static ServerPlayer player;
    /** Every look is another mix of these. The turns lie off the borders between two ways, and take in all sixteen a sign has. */
    static final float[] YAW = { 3f, 93f, 181f, 268f, 25f, 47f, 70f, 115f, 137f, 160f, 204f, 226f, 249f, 293f, 317f, 340f }, PITCH = { 2f, 63f, -61f, 30f, -28f, 86f, -85f };
    static final double[] AT = { 0.5, 0.2, 0.8, 0.45, 0.6 };
    static int looks;

    public static void main(String[] args) throws Exception {
        Vanilla.boot(Files.createTempDirectory(Path.of(System.getProperty("java.io.tmpdir")), "world"));
        Scene.open("placing", args[0]);
        Scene.flat(4, 5);
        var who = new GameProfile(new UUID(1, 1), "asked");
        player = new ServerPlayer(Vanilla.server, Scene.level, who, ClientInformation.createDefault());
        var line = new Connection(PacketFlow.SERVERBOUND);
        new EmbeddedChannel(line);
        new ServerGamePacketListenerImpl(Vanilla.server, line, player, CommonListenerCookie.createInitial(who, false));
        player.gameMode.changeGameModeForPlayer(GameType.SURVIVAL);
        for (Item i : BuiltInRegistries.ITEM) {
            if (Vanilla.owner(i.getClass(), Item.class, "useOn") == null) continue;
            looks = BuiltInRegistries.ITEM.getId(i);
            try { if (i instanceof BlockItem b) block(b); else tool(i); }
            catch (Throwable e) { System.out.println("vanilla fails on " + i + ": " + e); Scene.clear(); }
        }
        Scene.close("placing");
        Runtime.getRuntime().halt(0);
    }

    static BlockState of(Block b) { return b.defaultBlockState(); }

    static void block(BlockItem item) throws Exception {
        Block b = item.getBlock();
        Scene.lights = b instanceof BushBlock;
        BlockState stone = of(Blocks.STONE), own = of(b);
        // Against a block of stone, every face.
        Scene cube = new Scene().put(0, 0, 0, stone);
        for (int n = 0; n < 24; n++) click(cube, item, BlockPos.ZERO, Direction.values()[n % 6], n % 8 == 7);
        // Cocoa hangs on nothing else.
        Scene trunk = new Scene().put(0, 0, 0, of(Blocks.JUNGLE_LOG));
        for (int n = 0; n < 4; n++) click(trunk, item, BlockPos.ZERO, Direction.from2DDataValue(n), false);
        // On the ground: what holds it, and a few that do not.
        var grounds = new ArrayList<Scene>();
        for (BlockState g : AskRandomTicks.grounds()) grounds.add(new Scene().fill(-1, -1, -1, 1, -1, 1, g));
        for (Block g : List.of(Blocks.FARMLAND, Blocks.SOUL_SAND, Blocks.SOUL_SOIL, Blocks.CLAY, Blocks.OAK_FENCE, Blocks.OAK_LEAVES, Blocks.GLASS, Blocks.HOPPER)) grounds.add(new Scene().fill(-1, -1, -1, 1, -1, 1, of(g)));
        grounds.add(new Scene().fill(-1, -1, -1, 1, -1, 1, of(Blocks.SAND)).put(1, -1, 0, of(Blocks.WATER)));
        int held = 0, not = 0;
        for (Scene at : grounds) {
            if (held >= 6 && not >= 2) break;
            boolean came = tried(at, item, new BlockPos(0, -1, 0));
            if (came ? held++ >= 6 : not++ >= 2) continue;
            for (int n = 0; n < 2; n++) click(at, item, new BlockPos(0, -1, 0), Direction.UP, false);
        }
        // Into what gives way, and into water.
        for (BlockState in : List.of(of(Blocks.SHORT_GRASS), of(Blocks.SNOW), of(Blocks.SNOW).setValue(SnowLayerBlock.LAYERS, 3), of(Blocks.WATER), of(Blocks.LAVA), of(Blocks.FERN), of(Blocks.SEAGRASS), of(Blocks.FIRE))) {
            Scene at = new Scene().fill(-1, -1, -1, 1, -1, 1, of(Blocks.GRASS_BLOCK)).put(0, 0, 0, in);
            click(at, item, BlockPos.ZERO, Direction.UP, false);
            click(at, item, BlockPos.ZERO, Direction.NORTH, false);
        }
        Scene pool = new Scene().fill(-1, -1, -1, 1, -1, 1, stone).fill(-1, 0, -1, 1, 1, 1, of(Blocks.WATER));
        for (int n = 0; n < 2; n++) click(pool, item, new BlockPos(0, -1, 0), Direction.UP, false);
        Scene brook = new Scene().fill(-1, -1, -1, 1, -1, 1, stone).fill(-1, 0, -1, 1, 0, 1, of(Blocks.WATER).setValue(LiquidBlock.LEVEL, 3));
        click(brook, item, new BlockPos(0, -1, 0), Direction.UP, false);
        // Beside and onto more of itself.
        for (BlockState more : AskBlockUpdates.states(b)) {
            Scene at = new Scene().fill(-1, -1, -1, 1, -1, 1, of(Blocks.GRASS_BLOCK)).put(0, 0, 0, more);
            for (Direction face : Direction.values()) click(at, item, BlockPos.ZERO, face, looks % 3 == 0);
        }
        // Among neighbours it may join, and beneath one more.
        Scene among = new Scene().fill(-1, -1, -1, 1, -1, 1, stone).put(0, 0, -1, of(Blocks.OAK_FENCE)).put(0, 0, 1, stone).put(-1, 0, 0, of(Blocks.GLASS_PANE)).put(1, 0, 0, own);
        for (int n = 0; n < 4; n++) click(among, item, new BlockPos(0, -1, 0), Direction.UP, false);
        Scene under = new Scene().fill(-1, -1, -1, 1, -1, 1, stone).put(0, 1, 0, stone).put(0, 0, 1, of(Blocks.REDSTONE_BLOCK)).put(1, 0, 0, stone);
        for (int n = 0; n < 4; n++) click(under, item, new BlockPos(0, -1, 0), Direction.UP, false);
    }

    static final List<BlockState> WORKED = new ArrayList<>();
    /** What tools are tried on: a block of each class with states a tool could change, and all the wood, copper and soil. */
    static List<BlockState> worked() {
        if (!WORKED.isEmpty()) return WORKED;
        var classes = new HashSet<Class<?>>();
        for (Block b : BuiltInRegistries.BLOCK) {
            String name = Scene.name(b);
            boolean soil = name.matches(".*(dirt|grass_block|podzol|mycelium|path|mud|moss_block|nylium|netherrack|farmland).*"), wood = name.matches("(stripped_)?(oak|cherry|warped)_(log|wood|stem|hyphae|planks)|bamboo_block"), copper = name.matches("(waxed_)?(exposed_|weathered_|oxidized_)?(copper_block|cut_copper|copper_door|copper_trapdoor|cut_copper_stairs|cut_copper_slab|copper_bulb|copper_grate|chiseled_copper)|(waxed_)?(exposed|weathered|oxidized)_copper");
            if (classes.add(b.getClass()) || soil || wood || copper) WORKED.add(of(b));
            if (b instanceof CampfireBlock || b instanceof AbstractCandleBlock && classes.add(CandleBlock.class) || b instanceof CropBlock) for (BlockState s : AskBlockUpdates.states(b)) WORKED.add(s);
        }
        return WORKED;
    }

    static void tool(Item item) throws Exception {
        Scene.lights = false;
        int nothing = 0;
        for (BlockState s : worked()) {
            Scene at = new Scene().put(0, -1, 0, of(Blocks.STONE)).put(0, 0, 0, s);
            boolean came = tried(at, item, BlockPos.ZERO);
            if (!came && nothing++ >= 12) continue;
            click(at, item, BlockPos.ZERO, Direction.UP, false);
            if (came) { click(at, item, BlockPos.ZERO, Direction.NORTH, false); click(at, item, BlockPos.ZERO, Direction.DOWN, true); }
        }
    }

    static BlockHitResult hit(BlockPos at, Direction face, double x, double y, double z) {
        if (face.getAxis() == Direction.Axis.X) x = face == Direction.EAST ? 1 : 0;
        if (face.getAxis() == Direction.Axis.Y) y = face == Direction.UP ? 1 : 0;
        if (face.getAxis() == Direction.Axis.Z) z = face == Direction.SOUTH ? 1 : 0;
        BlockPos p = Scene.MID.offset(at);
        return new BlockHitResult(new Vec3(p.getX() + (float) x, p.getY() + (float) y, p.getZ() + (float) z), face, p, false);
    }

    /** Whether anything comes of a click on top of it. */
    static boolean tried(Scene scene, Item item, BlockPos at) throws Exception {
        scene.lay();
        hold(item, 0, 0, false);
        player.gameMode.useItemOn(player, Scene.level, player.getMainHandItem(), InteractionHand.MAIN_HAND, hit(at, Direction.UP, 0.5, 1, 0.5));
        player.closeContainer();
        boolean came = !Scene.changes().isEmpty();
        Scene.putBack();
        return came;
    }

    static void hold(Item item, float yaw, float pitch, boolean sneaks) {
        player.getInventory().clearContent();
        player.getInventory().selected = 0;
        player.setItemInHand(InteractionHand.MAIN_HAND, new ItemStack(item, Math.min(5, item.getDefaultMaxStackSize())));
        player.getCooldowns().removeCooldown(item);
        player.setPos(Scene.MID.getX() + 0.5, Scene.MID.getY() + 20, Scene.MID.getZ() + 0.5);
        player.setYRot(yaw); player.setXRot(pitch); player.setYHeadRot(yaw);
        player.setShiftKeyDown(sneaks);
    }

    static void click(Scene scene, Item item, BlockPos at, Direction face, boolean sneaks) throws Exception {
        int n = looks++;
        float yaw = YAW[n % YAW.length], pitch = PITCH[n / 3 % PITCH.length];
        double x = AT[n % 5], y = AT[n / 2 % 5], z = AT[n / 5 % 5];
        BlockHitResult hit = hit(at, face, x, y, z);
        scene.lay();
        hold(item, yaw, pitch, sneaks);
        Scene.level.random.setSeed(0);
        player.getRandom().setSeed(0);
        player.gameMode.useItemOn(player, Scene.level, player.getMainHandItem(), InteractionHand.MAIN_HAND, hit);
        player.closeContainer();
        // Creatures and carts that come of a click are another family's.
        for (Entity e : Scene.level.getAllEntities()) if (!(e instanceof ItemEntity)) { Scene.putBack(); return; }
        String came = Scene.changes(), waits = Scene.waits();
        ItemStack left = player.getMainHandItem();
        String name = BuiltInRegistries.ITEM.getKey(item).getPath();
        var things = new LinkedHashSet<String>(List.of("item-useOn/" + name));
        if (item instanceof BlockItem) {
            things.add("item-place/" + name);
            // The blocks the click was about: what it put down, and what gave way to it or did not.
            for (String cell : came.isEmpty() ? new String[0] : came.split(" ")) {
                Block b = Block.stateById(Integer.parseInt(cell.substring(cell.lastIndexOf(',') + 1))).getBlock();
                if (b.asItem() == item) for (String m : List.of("getStateForPlacement", "setPlacedBy")) if (has(b, m)) things.add("block-" + m + "/" + Scene.name(b));
            }
            Block met = Block.stateById(Scene.id(scene.at(at))).getBlock();
            if (has(met, "canBeReplaced")) things.add("block-canBeReplaced/" + Scene.name(met));
        }
        String answer = came.isEmpty() && waits.isEmpty() ? "" : (came + " " + waits).strip() + " =" + BuiltInRegistries.ITEM.getId(left.getItem()) + "," + left.getCount() + "," + left.getDamageValue();
        var asked = new StringJoiner(" ");
        asked.add("" + BuiltInRegistries.ITEM.getId(item)).add("" + new ItemStack(item, Math.min(5, item.getDefaultMaxStackSize())).getCount());
        asked.add(at.getX() + " " + at.getY() + " " + at.getZ()).add("" + face.get3DDataValue());
        // In hundredths, as is the look.
        for (double d : new double[] { hit.getLocation().x - hit.getBlockPos().getX(), hit.getLocation().y - hit.getBlockPos().getY(), hit.getLocation().z - hit.getBlockPos().getZ(), yaw, pitch }) asked.add("" + Math.round(d * 100));
        asked.add(sneaks ? "1" : "0");
        scene.tell();
        Scene.question(String.join("+", things), asked.toString(), answer);
        Scene.putBack();
    }

    static boolean has(Block b, String method) { return Vanilla.owner(b.getClass(), Block.class, method) != null; }
}
