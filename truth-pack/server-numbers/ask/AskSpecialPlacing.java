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
import net.minecraft.world.item.*;
import net.minecraft.world.item.context.UseOnContext;
import net.minecraft.world.level.GameType;
import net.minecraft.world.level.block.*;

final class AskSpecialPlacing {
    static int permission;

    /** Overrides without an item that places the block. Use a real context on the top of each floor. */
    static void indirect(ServerPlayer player) throws Exception {
        var wall = StandingAndWallBlockItem.class.getDeclaredField("wallBlock");
        wall.setAccessible(true);
        var placed = new HashSet<Block>();
        for (Item item : BuiltInRegistries.ITEM) if (item instanceof BlockItem b) {
            placed.add(b.getBlock());
            if (b instanceof StandingAndWallBlockItem) placed.add((Block)wall.get(b));
        }
        player.gameMode.changeGameModeForPlayer(GameType.SURVIVAL);
        for (Block b : BuiltInRegistries.BLOCK) {
            if (placed.contains(b) || !AskPlacing.has(b,"getStateForPlacement")) continue;
            for (Block floor : List.of(Blocks.STONE, Blocks.SOUL_SAND))
            for (Block above : List.of(Blocks.WATER, Blocks.AIR, Blocks.STONE, Blocks.OAK_LOG)) {
                new Scene().put(0,-1,0,floor.defaultBlockState()).put(0,1,0,above.defaultBlockState()).lay();
                AskPlacing.hold(Items.STONE,3,90,false);
                var hit = AskPlacing.hit(new BlockPos(0,-1,0),Direction.UP,0.5,1,0.5);
                var context = new net.minecraft.world.item.context.BlockPlaceContext(player,InteractionHand.MAIN_HAND,player.getMainHandItem(),hit);
                Scene.level.random.setSeed(0);
                var result = b.getStateForPlacement(context);
                Scene.question("block-getStateForPlacement/"+Scene.name(b), "direct "+Scene.id(b.defaultBlockState()),
                    result == null ? "state=none" : "state="+Scene.id(result));
                Scene.putBack();
            }
        }
    }
    public static void main(String[] args) throws Exception {
        Vanilla.boot(Files.createTempDirectory(Path.of(System.getProperty("java.io.tmpdir")), "world"));
        Scene.open("special-placing", args[0]);
        Scene.flat(4, 5);
        Scene.lights = false;
        var who = new GameProfile(new UUID(1, 1), "hero");
        var player = AskPlacing.player = new ServerPlayer(Vanilla.server, Scene.level, who, ClientInformation.createDefault()) {
            @Override protected int getPermissionLevel() { return permission; }
        };
        var line = new Connection(PacketFlow.SERVERBOUND);
        new EmbeddedChannel(line);
        new ServerGamePacketListenerImpl(Vanilla.server, line, player, CommonListenerCookie.createInitial(who, false));
        for (Item item : BuiltInRegistries.ITEM) {
            boolean water = item instanceof PlaceOnWaterBlockItem;
            if (!water && !(item instanceof GameMasterBlockItem)) continue;
            var block = ((BlockItem)item).getBlock();
            var key = BuiltInRegistries.ITEM.getKey(item).getPath();
            var id = BuiltInRegistries.ITEM.getId(item);
            player.gameMode.changeGameModeForPlayer(water ? GameType.SURVIVAL : GameType.CREATIVE);
            for (int level : water ? new int[]{0} : new int[]{1,2}) {
                permission = level;
                for (Direction face : Direction.values()) {
                    var base = water ? Blocks.WATER : Blocks.STONE;
                    new Scene().put(0,0,0,base.defaultBlockState()).lay();
                    AskPlacing.hold(item, 3, 90, false);
                    player.setPos(Scene.MID.getX()+0.5,Scene.MID.getY()+2,Scene.MID.getZ()+0.5);
                    var hand = InteractionHand.MAIN_HAND;
                    var hit = AskPlacing.hit(BlockPos.ZERO,face,0.5,0.5,0.5);
                    Scene.level.random.setSeed(0);
                    player.getRandom().setSeed(0);
                    var held = player.getMainHandItem();
                    String how = id+" "+held.getCount()+" 0 0 0 "+face.get3DDataValue()+" "+(50+50*face.getStepX())+" "+(50+50*face.getStepY())+" "+(50+50*face.getStepZ())+" 300 9000 0 "+level;
                    var things = new ArrayList<String>(List.of("item-useOn/"+key));
                    if (water) {
                        var direct = held.useOn(new UseOnContext(player,hand,hit));
                        if (!Scene.changes().isEmpty() || direct != net.minecraft.world.InteractionResult.PASS) throw new IllegalStateException(key);
                        things.add("item-use/"+key);
                    }
                    things.add("item-place/"+key);
                    if (water) item.use(Scene.level,player,hand);
                    else player.gameMode.useItemOn(player,Scene.level,held,hand,hit);
                    player.closeContainer();
                    String changes = Scene.changes(), waits = Scene.waits();
                    if (!changes.isEmpty() && AskPlacing.has(block,"getStateForPlacement")) things.add("block-getStateForPlacement/"+Scene.name(block));
                    var left = player.getMainHandItem();
                    String result = (changes+" "+waits).strip();
                    Scene.question(String.join("+",things), how, (result.isEmpty() ? "" : result+" ")+"="+BuiltInRegistries.ITEM.getId(left.getItem())+","+left.getCount()+","+left.getDamageValue());
                    Scene.putBack();
                }
            }
        }
        indirect(player);
        Scene.close("special-placing");
        Runtime.getRuntime().halt(0);
    }
}
