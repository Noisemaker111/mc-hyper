import java.nio.file.*;
import java.util.*;
import net.minecraft.core.*;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.nbt.*;
import net.minecraft.network.protocol.game.ClientboundLevelEventPacket;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.world.Difficulty;
import net.minecraft.world.SimpleMenuProvider;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.vehicle.MinecartChest;
import net.minecraft.world.entity.vehicle.MinecartCommandBlock;
import net.minecraft.world.inventory.ChestMenu;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.level.BlockEventData;
import net.minecraft.world.level.GameRules;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.entity.*;
import net.minecraft.world.level.block.piston.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.*;
import net.minecraft.world.level.levelgen.structure.BoundingBox;

/** Active scenes for block callbacks that stay silent without a tile, dimension, opener, or minecart. */
class AskDormantBlocks {
    static final String TICK = "tick", PLACE = "onPlace", NEIGHBOR = "neighborChanged", RANDOM = "randomTick";
    static BlockState state(Block b) { return b.defaultBlockState(); }
    static Scene floor() { return new Scene().fill(-2, -1, -2, 2, -1, 2, state(Blocks.STONE)); }

    static Map<String, String> savedTile(ServerLevel level, BlockPos p) {
        var out = new TreeMap<String, String>();
        var tile = level.getBlockEntity(p);
        if (tile == null) return out;
        CompoundTag tag = tile.saveWithoutMetadata(Vanilla.registries);
        for (String key : tag.getAllKeys()) {
            if (key.equals("id") || key.equals("x") || key.equals("y") || key.equals("z") || key.equals("components")) continue;
            if (key.equals("LastOutput") || key.equals("LastExecution")) continue;
            Tag v = tag.get(key);
            if (v != null) out.put(key, v.getAsString());
        }
        return out;
    }

    static String tileDiff(Map<String, String> before, Map<String, String> after) {
        var parts = new ArrayList<String>();
        var keys = new TreeSet<String>(before.keySet());
        keys.addAll(after.keySet());
        for (String k : keys) {
            String b = before.get(k), a = after.get(k);
            if (!Objects.equals(b, a)) parts.add("saved." + k + "=" + (a == null ? "" : a));
        }
        return String.join(" ", parts);
    }

    static void askUpdate(Scene scene, BlockState s, String action, String nbt, String extraNbtAt100, int viewers, boolean openMenu, boolean spawning, long seed) throws Exception {
        Block b = s.getBlock();
        scene.put(0, 0, 0, s).lay();
        var level = Scene.level;
        var p = Scene.MID;
        level.getGameRules().getRule(GameRules.RULE_DOMOBSPAWNING).set(spawning, Vanilla.server);
        Vanilla.server.setDifficulty(Difficulty.NORMAL, true);
        if (nbt != null) {
            var tile = Objects.requireNonNull(level.getBlockEntity(p));
            tile.loadWithComponents(TagParser.parseTag(nbt), Vanilla.registries);
        }
        if (extraNbtAt100 != null) {
            var tile = Objects.requireNonNull(level.getBlockEntity(p.east()));
            tile.loadWithComponents(TagParser.parseTag(extraNbtAt100), Vanilla.registries);
        }
        ServerPlayer player = null;
        if (viewers > 0) {
            player = (ServerPlayer) AskMobs.make(EntityType.PLAYER, 0, 0, 1);
            var tile = level.getBlockEntity(p);
            if (openMenu) {
                if (tile instanceof BarrelBlockEntity barrel) {
                    player.openMenu(barrel);
                } else if (tile instanceof ChestBlockEntity chest) {
                    player.openMenu(chest);
                } else if (tile instanceof EnderChestBlockEntity ender) {
                    var inv = player.getEnderChestInventory();
                    inv.setActiveChest(ender);
                    player.openMenu(new SimpleMenuProvider((id, pinv, pl) -> ChestMenu.threeRows(id, pinv, inv), net.minecraft.network.chat.Component.empty()));
                }
            } else {
                if (tile instanceof BarrelBlockEntity barrel) barrel.startOpen(player);
                else if (tile instanceof ChestBlockEntity chest) chest.startOpen(player);
                else if (tile instanceof EnderChestBlockEntity ender) ender.startOpen(player);
            }
            // Clear the initial 5-tick schedule that startOpen queued so we only observe what tick() itself does.
            level.getBlockTicks().clearArea(new BoundingBox(-64, -64, -64, 64, 319, 64));
        }
        var beforeTile = nbt != null ? savedTile(level, p) : Map.<String, String>of();
        var events = (Collection<?>) Vanilla.get(ServerLevel.class, level, "blockEvents");
        events.clear();
        level.random.setSeed(seed);
        Watch.start(null);
        switch (action) {
            case PLACE -> s.onPlace(level, p, state(Blocks.AIR), false);
            case TICK -> s.tick(level, p, level.random);
            case NEIGHBOR -> level.neighborChanged(p, level.getBlockState(p.west()).getBlock(), p.west());
            case RANDOM -> s.randomTick(level, p, level.random);
        }
        var result = new ArrayList<String>();
        for (var packet : Watch.sent) if (packet instanceof ClientboundLevelEventPacket e)
            result.add("event=" + e.getType() + "," + e.getData());
        for (var row : events) {
            var e = (BlockEventData) row;
            result.add("queue=" + Watch.rel(e.pos()) + "," + e.paramA() + "," + e.paramB());
        }
        for (var entity : Watch.all()) if (!entity.isRemoved() && entity != player)
            result.add("born=" + BuiltInRegistries.ENTITY_TYPE.getKey(entity.getType()).getPath());
        if (nbt != null) {
            String td = tileDiff(beforeTile, savedTile(level, p));
            if (!td.isEmpty()) result.add(td);
        }
        String changes = Scene.changes(), waits = Scene.waits();
        if (!changes.isEmpty()) result.add(changes);
        if (!waits.isEmpty()) result.add(waits);

        var rest = new ArrayList<String>();
        rest.add("dormant");
        if (seed != 1L) rest.add("seed=" + seed);
        if (spawning) rest.add("spawning=1");
        if (viewers > 0) rest.add("viewers=" + (openMenu ? viewers : 0));
        if (nbt != null) rest.add("nbt=" + nbt.replace(" ", "%20"));
        if (extraNbtAt100 != null) rest.add("east=" + extraNbtAt100.replace(" ", "%20"));
        Scene.question("block-" + action + "/" + Scene.name(b), String.join(" ", rest), String.join(" ", result));

        if (player != null) {
            player.closeContainer();
            AskMobs.clean();
        }
        events.clear();
        level.removeBlockEntity(p);
        level.removeBlockEntity(p.east());
        Scene.putBack();
    }

    static void askNetherWetSponge() throws Exception {
        var nether = Objects.requireNonNull(Vanilla.server.getLevel(Level.NETHER));
        var p = Scene.MID;
        var s = state(Blocks.WET_SPONGE);
        for (boolean inNether : List.of(false, true)) {
            var level = inNether ? nether : Scene.level;
            new Scene().put(0, 0, 0, s).lay();
            if (inNether) level.setBlock(p, s, Scene.QUIET);
            level.random.setSeed(1);
            Watch.start(null);
            s.onPlace(level, p, state(Blocks.AIR), false);
            var result = new ArrayList<String>();
            for (var packet : Watch.sent) if (packet instanceof ClientboundLevelEventPacket e)
                result.add("event=" + e.getType() + "," + e.getData());
            BlockState after = level.getBlockState(p);
            if (after != s) result.add("0,0,0," + Scene.id(after));
            Scene.question("block-onPlace/wet_sponge", "dormant dim=" + (inNether ? "nether" : "overworld"), String.join(" ", result));
            if (inNether) level.setBlock(p, state(Blocks.AIR), Scene.QUIET);
            Scene.putBack();
        }
    }

    static void askDetectorRail() throws Exception {
        var s = state(Blocks.DETECTOR_RAIL).setValue(DetectorRailBlock.POWERED, true);
        var level = Scene.level;
        var p = Scene.MID;
        for (int count : new int[] { 0, 1, 64 }) {
            floor().put(0, 0, 0, s).lay();
            var cart = new MinecartChest(level, p.getX() + 0.5, p.getY() + 0.0625, p.getZ() + 0.5);
            if (count > 0) cart.setItem(0, new ItemStack(Items.DIAMOND, count));
            level.addFreshEntity(cart);
            int sig = s.getAnalogOutputSignal(level, p);
            Scene.question("block-getAnalogOutputSignal/detector_rail", "cart chest " + count, sig == 0 ? "" : "" + sig);
            cart.discard();
            Scene.putBack();
        }
        for (int ok : new int[] { 0, 7, 15 }) {
            floor().put(0, 0, 0, s).lay();
            var cart = new MinecartCommandBlock(level, p.getX() + 0.5, p.getY() + 0.0625, p.getZ() + 0.5);
            cart.getCommandBlock().setSuccessCount(ok);
            level.addFreshEntity(cart);
            int sig = s.getAnalogOutputSignal(level, p);
            Scene.question("block-getAnalogOutputSignal/detector_rail", "cart command " + ok, sig == 0 ? "" : "" + sig);
            cart.discard();
            Scene.putBack();
        }
    }

    static void askMovingPiston() throws Exception {
        var s = state(Blocks.MOVING_PISTON);
        var level = Scene.level;
        var p = Scene.MID;
        record Case(BlockState moved, Direction dir, boolean extending, boolean source) {}
        var cases = List.of(
            new Case(state(Blocks.STONE), Direction.EAST, true, false),
            new Case(state(Blocks.SLIME_BLOCK), Direction.UP, true, false),
            new Case(state(Blocks.PISTON_HEAD).setValue(PistonHeadBlock.FACING, Direction.NORTH), Direction.NORTH, false, true)
        );
        for (var c : cases) {
            for (int ticks : new int[] { 1, 2, 3 }) {
                floor().put(0, 0, 0, s).lay();
                var be = (PistonMovingBlockEntity) MovingPistonBlock.newMovingBlockEntity(p, s, c.moved, c.dir, c.extending, c.source);
                level.setBlockEntity(be);
                for (int n = 0; n < ticks; n++) {
                    var now = level.getBlockEntity(p);
                    if (!(now instanceof PistonMovingBlockEntity m)) break;
                    PistonMovingBlockEntity.tick(level, p, level.getBlockState(p), m);
                }
                var result = new ArrayList<String>();
                if (level.getBlockEntity(p) instanceof PistonMovingBlockEntity m) {
                    result.add("progress=" + Watch.number(m.getProgress(1.0f)));
                }
                String changes = Scene.changes();
                if (!changes.isEmpty()) result.add(changes);
                Scene.question(
                    "block-entity-tick/piston~moving_piston",
                    "moving moved=" + Scene.id(c.moved) + " dir=" + c.dir.get3DDataValue() + " ext=" + (c.extending ? 1 : 0) + " src=" + (c.source ? 1 : 0) + " ticks=" + ticks,
                    String.join(" ", result)
                );
                level.removeBlockEntity(p);
                Scene.putBack();
            }
        }
    }

    static void askCauldronNoOp() throws Exception {
        var point = state(Blocks.POINTED_DRIPSTONE).setValue(PointedDripstoneBlock.TIP_DIRECTION, Direction.DOWN);
        for (BlockState s : List.of(state(Blocks.LAVA_CAULDRON), state(Blocks.POWDER_SNOW_CAULDRON))) {
            for (Block fluid : List.of(Blocks.WATER, Blocks.LAVA)) {
                var scene = floor().put(0, 2, 0, point).put(0, 3, 0, state(Blocks.DRIPSTONE_BLOCK)).put(0, 4, 0, state(fluid));
                scene.put(0, 0, 0, s).lay();
                Scene.level.random.setSeed(1);
                s.tick(Scene.level, Scene.MID, Scene.level.random);
                BlockState after = Scene.level.getBlockState(Scene.MID);
                Scene.question("block-tick/" + Scene.name(s.getBlock()), "dormant still", "state=" + Scene.id(after));
                Scene.putBack();
            }
        }
    }

    public static void main(String[] args) throws Exception {
        Vanilla.boot(Files.createTempDirectory(Path.of(System.getProperty("java.io.tmpdir")), "world"));
        Scene.open("dormant-blocks", args[0]);
        Scene.flat(3, 5);
        Scene.lights = false;
        AskMobs.level = AskItems.level = Scene.level;
        Watch.listen();

        // 1. Comparator onPlace with nonzero OutputSignal lights a lamp in front.
        var comp = state(Blocks.COMPARATOR).setValue(DiodeBlock.FACING, Direction.NORTH).setValue(DiodeBlock.POWERED, true);
        askUpdate(floor().put(0, 0, 1, state(Blocks.REDSTONE_LAMP)), comp, PLACE, "{OutputSignal:15}", null, 0, false, false, 1L);
        askUpdate(floor().put(0, 0, 1, state(Blocks.REDSTONE_LAMP)), comp, PLACE, "{OutputSignal:0}", null, 0, false, false, 1L);

        // 2. Command blocks: tick (impulse, repeating, chain) and neighborChanged (chain).
        var imp = state(Blocks.COMMAND_BLOCK).setValue(CommandBlock.FACING, Direction.EAST);
        var rep = state(Blocks.REPEATING_COMMAND_BLOCK).setValue(CommandBlock.FACING, Direction.EAST);
        var chn = state(Blocks.CHAIN_COMMAND_BLOCK).setValue(CommandBlock.FACING, Direction.EAST);
        askUpdate(floor(), imp, TICK, "{Command:\"setblock ~ ~1 ~ stone\",powered:1b,auto:0b,conditionMet:1b}", null, 0, false, false, 1L);
        askUpdate(floor().put(1, 0, 0, chn), imp, TICK, "{Command:\"setblock ~ ~1 ~ stone\",powered:1b,auto:0b,conditionMet:1b}", "{Command:\"setblock ~ ~1 ~ dirt\",auto:1b,conditionMet:1b}", 0, false, false, 1L);
        askUpdate(floor(), imp.setValue(CommandBlock.CONDITIONAL, true), TICK, "{Command:\"setblock ~ ~1 ~ stone\",powered:1b,auto:0b,conditionMet:0b}", null, 0, false, false, 1L);
        askUpdate(floor(), rep, TICK, "{Command:\"setblock ~ ~1 ~ stone\",auto:1b,conditionMet:1b}", null, 0, false, false, 1L);
        askUpdate(floor().put(0, 0, 1, state(Blocks.COMPARATOR).setValue(DiodeBlock.FACING, Direction.NORTH)), chn, TICK, "{SuccessCount:7,auto:1b,conditionMet:1b}", null, 0, false, false, 1L);
        askUpdate(floor().put(-1, 0, 0, state(Blocks.REDSTONE_BLOCK)), chn, NEIGHBOR, "{auto:0b,powered:0b}", null, 0, false, false, 1L);
        askUpdate(floor().put(-1, 0, 0, state(Blocks.STONE)), chn, NEIGHBOR, "{auto:0b,powered:1b}", null, 0, false, false, 1L);

        // 3. Container lid recheckOpen ticks: open (reschedules 5t) and closed (barrel state / chest event).
        for (Block b : List.of(Blocks.BARREL, Blocks.CHEST, Blocks.TRAPPED_CHEST, Blocks.ENDER_CHEST)) {
            BlockState s = b == Blocks.BARREL ? state(b).setValue(BarrelBlock.OPEN, true) : state(b);
            askUpdate(floor(), s, TICK, null, null, 1, true, false, 1L);
            askUpdate(floor(), s, TICK, null, null, 1, false, false, 1L);
        }

        // 4. Wet sponge dries when placed in the Nether.
        askNetherWetSponge();

        // 5. Structure block neighborChanged latches powered state.
        var sb = state(Blocks.STRUCTURE_BLOCK).setValue(StructureBlock.MODE, StructureMode.LOAD);
        askUpdate(floor().put(-1, 0, 0, state(Blocks.REDSTONE_BLOCK)), sb, NEIGHBOR, "{mode:\"LOAD\",powered:0b}", null, 0, false, false, 1L);
        askUpdate(floor().put(-1, 0, 0, state(Blocks.STONE)), sb, NEIGHBOR, "{mode:\"LOAD\",powered:1b}", null, 0, false, false, 1L);

        // 6. Nether portal randomTick spawns a zombified piglin when random.nextInt(2000) < difficulty (2).
        long spawnSeed = 0L;
        var rng = net.minecraft.util.RandomSource.create();
        for (long cand = 1L; cand < 100000L; cand++) {
            rng.setSeed(cand);
            if (rng.nextInt(2000) < 2) { spawnSeed = cand; break; }
        }
        var portal = new Scene().put(0, -1, 0, state(Blocks.OBSIDIAN));
        askUpdate(portal, state(Blocks.NETHER_PORTAL), RANDOM, null, null, 0, false, true, spawnSeed);
        askUpdate(portal, state(Blocks.NETHER_PORTAL), RANDOM, null, null, 0, false, true, 1L);
        askUpdate(portal, state(Blocks.NETHER_PORTAL), RANDOM, null, null, 0, false, false, spawnSeed);

        // 7. Detector rail analog output with chest / command block minecart.
        askDetectorRail();

        // 8. Moving piston block entity ticks (progress + landing).
        askMovingPiston();

        // 9. Unchanging cauldron dripstone ticks (lava_cauldron, powder_snow_cauldron).
        askCauldronNoOp();

        Scene.close("dormant-blocks");
        Runtime.getRuntime().halt(0);
    }
}
