import java.nio.file.*;
import java.util.*;
import net.minecraft.core.*;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.protocol.game.ClientboundLevelEventPacket;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.level.BlockEventData;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.piston.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.*;

/// Trigger the callbacks which make a structure, power a neighbour, call for a
/// block event, or run against the blocks above. Include the queued events.
class AskLiveUpdates {
    static final String TICK = "tick", PLACE = "onPlace", NEIGHBOR = "neighborChanged";
    static BlockState state(Block b) { return b.defaultBlockState(); }
    static void ask(Scene scene, BlockState s, String action) throws Exception {
        Block b = s.getBlock();
        if (!AskBlockUpdates.has(b, action)) return;
        scene.put(0, 0, 0, s).lay();
        var level = Scene.level;
        var p = Scene.MID;
        var events = (Collection<?>) Vanilla.get(ServerLevel.class, level, "blockEvents");
        events.clear();
        level.random.setSeed(1);
        Watch.start(null);
        switch (action) {
            case PLACE -> s.onPlace(level, p, state(Blocks.AIR), false);
            case TICK -> s.tick(level, p, level.random);
            case NEIGHBOR -> level.neighborChanged(p, level.getBlockState(p.west()).getBlock(), p.west());
        }
        var result = new ArrayList<String>();
        for (var packet : Watch.sent) if (packet instanceof ClientboundLevelEventPacket e)
            result.add("event=" + e.getType() + "," + e.getData());
        for (var row : events) {
            var e = (BlockEventData) row;
            result.add("queue=" + Watch.rel(e.pos()) + "," + e.paramA() + "," + e.paramB());
        }
        for (var entity : Watch.all()) if (!entity.isRemoved())
            result.add("born=" + BuiltInRegistries.ENTITY_TYPE.getKey(entity.getType()).getPath());
        String changes = Scene.changes(), waits = Scene.waits();
        if (!changes.isEmpty()) result.add(changes);
        if (!waits.isEmpty()) result.add(waits);
        Scene.question("block-" + action + "/" + Scene.name(b), "live", String.join(" ", result));
        events.clear();
        Scene.putBack();
    }
    static Scene floor() { return new Scene().fill(-2, -1, -2, 2, -1, 2, state(Blocks.STONE)); }
    static Scene power(Block b) { return floor().put(-1, 0, 0, state(b)); }
    static void inspect(Block b) throws Exception {
        var s = state(b);
        if (b instanceof ComposterBlock) for (var a : b.getStateDefinition().getPossibleStates()) {
            ask(floor(), a, PLACE); ask(floor(), a, TICK);
        }
        if (b instanceof CarvedPumpkinBlock) {
            for (Direction down : Direction.values()) for (Direction side : Direction.values()) {
                if (down.getAxis() == side.getAxis()) continue;
                var mid = BlockPos.ZERO.relative(down);
                var foot = mid.relative(down);
                for (boolean blocked : List.of(false, true)) {
                    var scene = new Scene();
                    for (BlockPos at : List.of(mid, foot, mid.relative(side), mid.relative(side.getOpposite())))
                        scene.put(at.getX(), at.getY(), at.getZ(), state(Blocks.IRON_BLOCK));
                    if (blocked) scene.put(side.getStepX(), side.getStepY(), side.getStepZ(), state(Blocks.STONE));
                    ask(scene, s, PLACE);
                }
                ask(new Scene().put(mid.getX(), mid.getY(), mid.getZ(), state(Blocks.SNOW_BLOCK)).put(foot.getX(), foot.getY(), foot.getZ(), state(Blocks.SNOW_BLOCK)), s, PLACE);
            }
            for (Block body : List.of(Blocks.SNOW_BLOCK, Blocks.IRON_BLOCK))
                for (int dx = 0; dx < 2; dx++) for (boolean arms : List.of(false, true)) {
                    var scene = new Scene().fill(0, -2, 0, 0, -1, 0, state(body));
                    if (arms) scene.fill(-dx, -1, dx - 1, dx, -1, 1 - dx, state(body));
                    ask(scene, s, PLACE);
                }
        }
        if (b instanceof TurtleEggBlock) for (Block ground : List.of(Blocks.SAND, Blocks.RED_SAND, Blocks.STONE))
            ask(new Scene().put(0, -1, 0, state(ground)), s, PLACE);
        if (b instanceof PistonBaseBlock || b instanceof TntBlock || b instanceof DiodeBlock)
            for (Block side : List.of(Blocks.STONE, Blocks.REDSTONE_BLOCK)) {
                ask(power(side), s, PLACE);
                ask(power(side), s, NEIGHBOR);
            }
        if (b instanceof PistonHeadBlock) for (Block base : List.of(Blocks.PISTON, Blocks.STICKY_PISTON))
            ask(floor().put(0, 0, 1, state(base).setValue(PistonBaseBlock.EXTENDED, true)), s, NEIGHBOR);
        if (b instanceof DiodeBlock)
            for (var a : b.getStateDefinition().getPossibleStates()) if (a.getValue(DiodeBlock.FACING) == Direction.NORTH)
                ask(floor().put(0, 0, 1, state(Blocks.REDSTONE_LAMP)), a, PLACE);
        if (b instanceof BaseRailBlock)
            ask(floor().put(1, 0, 0, s).put(0, 0, -1, s), s, PLACE);
        if (b instanceof TripWireBlock) {
            var hook = state(Blocks.TRIPWIRE_HOOK);
            ask(floor().put(0, 0, -2, state(Blocks.STONE)).put(0, 0, 2, state(Blocks.STONE))
                .put(0, 0, -1, hook.setValue(TripWireHookBlock.FACING, Direction.SOUTH))
                .put(0, 0, 1, hook.setValue(TripWireHookBlock.FACING, Direction.NORTH)), s, PLACE);
        }
        if (b instanceof SpongeBlock || b instanceof MagmaBlock || b instanceof SoulSandBlock || b instanceof FarmBlock)
            for (Block top : List.of(Blocks.WATER, Blocks.STONE, Blocks.AIR))
                ask(floor().fill(0, 1, 0, 0, 3, 0, state(top)), s, b instanceof SpongeBlock ? PLACE : TICK);
        if (b instanceof AbstractCauldronBlock) {
            var point = state(Blocks.POINTED_DRIPSTONE).setValue(PointedDripstoneBlock.TIP_DIRECTION, Direction.DOWN);
            if (b == Blocks.CAULDRON) {
                for (Block gate : List.of(Blocks.AIR, Blocks.STONE, Blocks.DANDELION, Blocks.OAK_FENCE, Blocks.OAK_SIGN, Blocks.GLASS_PANE, Blocks.IRON_BARS, Blocks.COBWEB, Blocks.WATER, Blocks.OAK_TRAPDOOR, Blocks.TORCH, Blocks.LIGHTNING_ROD)) {
                    ask(floor().put(0, 1, 0, state(gate)).put(0, 2, 0, point).put(0, 3, 0, state(Blocks.STONE)).put(0, 4, 0, state(Blocks.WATER)), s, TICK);
                }
                for (int gap : new int[] { 1, 10, 11 }) for (int len : new int[] { 1, 10, 11 }) for (boolean wet : List.of(false, true)) {
                    var scene = floor().put(0, gap, 0, point.setValue(PointedDripstoneBlock.WATERLOGGED, wet)).put(0, gap + len, 0, state(Blocks.STONE)).put(0, gap + len + 1, 0, state(Blocks.WATER));
                    for (int n = 1; n < len; n++) scene.put(0, gap + n, 0, point.setValue(PointedDripstoneBlock.THICKNESS, DripstoneThickness.MIDDLE));
                    ask(scene, s, TICK);
                }
            }
            for (var a : b.getStateDefinition().getPossibleStates()) for (Block fluid : List.of(Blocks.WATER, Blocks.LAVA, Blocks.AIR))
                for (int length : new int[] { 1, 3 }) {
                    var scene = floor().put(0, 2, 0, point).put(0, 2 + length, 0, state(Blocks.DRIPSTONE_BLOCK)).put(0, 3 + length, 0, state(fluid));
                    for (int n = 1; n < length; n++) scene.put(0, 2 + n, 0, point.setValue(PointedDripstoneBlock.THICKNESS, n == length - 1 ? DripstoneThickness.BASE : DripstoneThickness.FRUSTUM));
                    ask(scene, a, TICK);
                }
        }
        if (b instanceof DispenserBlock || b instanceof CrafterBlock) ask(floor(), s, TICK);
    }
    public static void main(String[] args) throws Exception {
        Vanilla.boot(Files.createTempDirectory(Path.of(System.getProperty("java.io.tmpdir")), "world"));
        Scene.open("live-updates", args[0]);
        Scene.flat(4, 23);
        Scene.lights = false;
        Watch.listen();
        for (Block b : BuiltInRegistries.BLOCK) inspect(b);
        Scene.close("live-updates");
        Runtime.getRuntime().halt(0);
    }
}
