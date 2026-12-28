import java.lang.reflect.Method;
import java.nio.file.Path;
import java.util.*;
import java.util.stream.*;
import net.minecraft.core.*;
import net.minecraft.core.component.DataComponents;
import net.minecraft.core.registries.*;
import net.minecraft.server.level.*;
import net.minecraft.world.*;
import net.minecraft.world.entity.*;
import net.minecraft.world.entity.item.*;
import net.minecraft.world.entity.projectile.*;
import net.minecraft.world.item.*;
import net.minecraft.world.level.*;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.entity.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.*;
import net.minecraft.world.level.material.*;
import net.minecraft.world.level.storage.loot.LootParams;
import net.minecraft.world.level.storage.loot.parameters.*;
import net.minecraft.world.phys.*;

/** What every block is, and what each method of its own does that a hand, a mob, a shot, a blast, bone meal, rain or a fall calls.
 *  `Q block-<method>/<block> seed=<n> state=<id> name=value …`: the block stands in the middle of the scene before it. */
final class AskBlocks {
    static ServerLevel level;
    static Block block;
    static BlockState state;
    static String name;
    static BlockPos AT;

    interface Do { Object of(ServerPlayer p) throws Exception; }
    static boolean has(String method) { return Vanilla.owner(block.getClass(), Block.class, method) != null; }
    static Method method(String m, int takes) {
        for (Class<?> c = block.getClass(); c != null; c = c.getSuperclass()) for (Method x : c.getDeclaredMethods()) if (x.getName().equals(m) && x.getParameterCount() == takes && !x.isBridge()) { x.setAccessible(true); return x; }
        throw new IllegalStateException(m);
    }
    static ItemStack in;
    static final Map<String, Integer> idle = new HashMap<>();
    /** Asks once, or until `seeds` different answers have come of 24 seeds. Somebody with `in` in hand stands two blocks off. */
    static void ask(String m, String told, int seeds, java.util.function.Consumer<ServerPlayer> first, java.util.function.Function<ServerPlayer, Entity> other, Do act) throws Exception {
        var had = new HashSet<String>();
        for (int n = 0, kept = 0; n < (seeds > 1 ? 24 : 1) && kept < seeds; n++) {
            long seed = Scene.seed(n);
            String said = Watch.thrice("block " + m, () -> once(seed, first, other, act));
            if (said == null) return;
            if (!had.add(said)) continue;
            kept++;
            Scene.question("block" + (m.isEmpty() ? "/" : "-" + m + "/") + name, "seed=" + seed + " state=" + Scene.id(state) + (in.isEmpty() ? "" : " held=" + BuiltInRegistries.ITEM.getKey(in.getItem()).getPath()) + (told.isEmpty() ? "" : " " + told), said);
        }
    }
    static Map<String, String> once(long seed, java.util.function.Consumer<ServerPlayer> first, java.util.function.Function<ServerPlayer, Entity> other, Do act) throws Exception {
        try {
            var p = AskItems.hero(seed, in.copy());
            p.setPos(Watch.AT.x, Watch.AT.y, Watch.AT.z - 2);
            fill();
            first.accept(p);
            Entity o = other == null ? null : other.apply(p);
            AskMobs.dice(p, seed);
            Watch.start(p, o);
            Object back = act.of(p);
            if (back instanceof BlockState s) back = Scene.id(s);
            if (back instanceof ItemStack s) back = Watch.stack(s);
            if (back instanceof Collection<?> c) back = c.isEmpty() ? "nothing" : c.stream().map(x -> x instanceof ItemStack s ? Watch.stack(s) : String.valueOf(x)).collect(Collectors.joining("+"));
            if (back instanceof MenuProvider m) back = menu(m, p);
            return Watch.seen(p, back);
        } finally {
            // What was put into a block, or made of it, goes with it: each stands new the next time.
            var held = new ArrayList<BlockPos>();
            for (int c = 0; c < 4; c++) held.addAll(level.getChunk(c & 1, c >> 1).getBlockEntities().keySet());
            for (BlockPos at : held) level.removeBlockEntity(at);
            AskMobs.clean();
            for (BlockPos at : held) level.getBlockEntity(at);
        }
    }
    static String menu(MenuProvider m, ServerPlayer p) {
        var open = m.createMenu(1, p.getInventory(), p);
        String kind; try { kind = open == null ? "none" : BuiltInRegistries.MENU.getKey(open.getType()).getPath(); } catch (UnsupportedOperationException x) { kind = "own"; }
        return "menu:" + kind + "," + Watch.said(m.getDisplayName()) + "," + (open == null ? 0 : open.slots.size());
    }
    /** Whatever can hold something holds three diamonds, a sword and a stack of logs, as far as it takes them. */
    static boolean full;
    static void fill() {
        if (full && level.getBlockEntity(AT) instanceof Container c) { int n = 0; for (String s : List.of("diamond", "iron_sword", "oak_log")) { if (n >= c.getContainerSize()) break; var i = AskLoot.item(s); i.setCount(s.equals("diamond") ? 3 : i.getMaxStackSize()); if (c.canPlaceItem(n, i)) c.setItem(n, i); n++; } }
        if (level.getBlockEntity(AT) != null) level.getChunkAt(AT).setUnsaved(true); // so that it is put back as it was, empty
    }
    static final java.util.function.Consumer<ServerPlayer> NONE = p -> {};

    // ---- what it is ----

    static String facts() {
        var s = block.defaultBlockState(); var out = new TreeMap<String, String>();
        out.put("states", Scene.id(block.getStateDefinition().getPossibleStates().getFirst()) + "+" + block.getStateDefinition().getPossibleStates().size()); out.put("usual", "" + Scene.id(s));
        out.put("breaks-in", Watch.number(s.getDestroySpeed(level, AT))); out.put("blast", Watch.number(block.getExplosionResistance())); out.put("slides", Watch.number(block.getFriction()));
        if (block.getSpeedFactor() != 1) out.put("speed", Watch.number(block.getSpeedFactor())); if (block.getJumpFactor() != 1) out.put("jump", Watch.number(block.getJumpFactor()));
        if (s.requiresCorrectToolForDrops()) out.put("wants-tool", "1"); if (s.ignitedByLava()) out.put("lava-burns", "1"); if (s.canBeReplaced()) out.put("gives-way", "1"); if (s.isAir()) out.put("air", "1");
        out.put("pushed", s.getPistonPushReaction().name().toLowerCase(Locale.ROOT)); out.put("tune", s.instrument().getSerializedName());
        var t = s.getSoundType(); out.put("sounds", Watch.number(t.getVolume()) + "," + Watch.number(t.getPitch()) + "," + Watch.sound(t.getBreakSound()) + "," + Watch.sound(t.getStepSound()) + "," + Watch.sound(t.getPlaceSound()) + "," + Watch.sound(t.getHitSound()) + "," + Watch.sound(t.getFallSound()));
        int burns = (int) call(FireBlock.class, Blocks.FIRE, "getIgniteOdds", s), gone = (int) call(FireBlock.class, Blocks.FIRE, "getBurnOdds", s); if (burns + gone > 0) out.put("burns", burns + "," + gone);
        out.put("item", BuiltInRegistries.ITEM.getKey(block.asItem()).getPath());
        return Watch.line(out);
    }
    static Object call(Class<?> c, Object o, String m, BlockState s) { try { var x = c.getDeclaredMethod(m, BlockState.class); x.setAccessible(true); return x.invoke(o, s); } catch (ReflectiveOperationException e) { throw new RuntimeException(e); } }
    static String box(net.minecraft.world.phys.shapes.VoxelShape s) { return s.isEmpty() ? "none" : s.toAabbs().stream().map(b -> Watch.number(b.minX) + "," + Watch.number(b.minY) + "," + Watch.number(b.minZ) + ":" + Watch.number(b.maxX) + "," + Watch.number(b.maxY) + "," + Watch.number(b.maxZ)).sorted().collect(Collectors.joining("+")); }
    static void whatItIs() throws Exception {
        Scene.question("block/" + name, "", facts());
        for (BlockState s : AskBlockUpdates.states(block)) {
            var out = new TreeMap<String, String>();
            var one = net.minecraft.world.level.EmptyBlockGetter.INSTANCE;
            out.put("light", "" + s.getLightEmission()); out.put("dims", "" + s.getLightBlock(one, BlockPos.ZERO));
            try { out.put("shape", box(s.getShape(one, BlockPos.ZERO))); out.put("walls", box(s.getCollisionShape(one, BlockPos.ZERO))); out.put("conducts", "" + s.isRedstoneConductor(one, BlockPos.ZERO)); out.put("smothers", "" + s.isSuffocating(one, BlockPos.ZERO)); out.put("full-sides", Arrays.stream(Direction.values()).map(d -> s.isFaceSturdy(one, BlockPos.ZERO, d) ? "1" : "0").collect(Collectors.joining())); } catch (RuntimeException x) { }
            out.put("mobs-walk", Arrays.stream(net.minecraft.world.level.pathfinder.PathComputationType.values()).map(k -> s.isPathfindable(k) ? "1" : "0").collect(Collectors.joining()));
            if (!s.getFluidState().isEmpty()) out.put("fluid", BuiltInRegistries.FLUID.getKey(s.getFluidState().getType()).getPath() + "," + s.getFluidState().getAmount());
            out.put("ticks", "" + s.isRandomlyTicking()); out.put("needs-tool", "" + s.requiresCorrectToolForDrops());
            Scene.question("block/" + name, "asked=state state=" + Scene.id(s), Watch.line(out));
        }
    }

    // ---- what is done to it ----

    static final List<String> HANDS = List.of("flint_and_steel", "fire_charge", "water_bucket", "lava_bucket", "powder_snow_bucket", "bucket", "glass_bottle", "potion", "honeycomb", "ink_sac", "glow_ink_sac", "red_dye", "bone_meal", "shears", "iron_axe", "lead", "wheat", "apple", "beef", "torch", "candle", "red_candle", "poppy", "cactus", "red_mushroom", "book", "enchanted_book", "written_book", "writable_book", "music_disc_cat", "glowstone", "stick", "brick", "angler_pottery_sherd", "trial_key", "ominous_trial_key", "leather_helmet", "white_banner", "red_shulker_box", "leather_horse_armor", "player_head", "diamond", "pumpkin_seeds", "ender_eye", "end_crystal", "iron_ingot", "wolf_armor", "stone");
    static BlockHitResult hit(Direction face) { var c = Vec3.atCenterOf(AT).add(face.getStepX() * 0.5, face.getStepY() * 0.5 + 0.1, face.getStepZ() * 0.5); return new BlockHitResult(c, face, AT, false); }

    static void hands() throws Exception {
        in = ItemStack.EMPTY;
        if (has("useWithoutItem")) for (Direction face : List.of(Direction.UP, Direction.NORTH)) for (int mode = 0; mode < (level.getBlockEntity(AT) instanceof Container ? 2 : 1); mode++) { full = mode == 1; ask("useWithoutItem", "face=" + face.getName() + (full ? " holds=1" : ""), 1, NONE, null, p -> state.useWithoutItem(level, p, hit(face))); full = false; }
        if (has("useItemOn")) {
            var does = new ArrayList<String>();
            for (String held : HANDS) {
                in = AskLoot.item(held); in.setCount(Math.min(3, in.getMaxStackSize()));
                if (held.equals("potion")) in.set(DataComponents.POTION_CONTENTS, new net.minecraft.world.item.alchemy.PotionContents(net.minecraft.world.item.alchemy.Potions.WATER));
                Do use = p -> state.useItemOn(p.getMainHandItem(), level, p, InteractionHand.MAIN_HAND, hit(Direction.NORTH));
                Map<String, String> got;
                try { got = once(Scene.seed(0), NONE, null, use); } catch (Throwable x) { continue; }
                String way = got.remove("answer");
                if (got.isEmpty() && way.equals("PASS_TO_DEFAULT_BLOCK_INTERACTION")) continue;
                does.add(held);
                ask("useItemOn", "face=north", block instanceof ComposterBlock ? 2 : 1, NONE, null, use);
            }
            in = ItemStack.EMPTY;
            Scene.question("block-useItemOn/" + name, "state=" + Scene.id(state) + " among=" + String.join(",", HANDS), "yes=" + (does.isEmpty() ? "none" : String.join(",", does)));
        }
        if (has("attack")) ask("attack", "", 1, NONE, null, p -> { state.attack(level, AT, p); return null; });
        if (has("getMenuProvider")) ask("getMenuProvider", "", 1, NONE, null, p -> { var m = state.getMenuProvider(level, AT); return m == null ? "none" : m; });
        // No server code calls this one (picking a block is the client's work); it is on the list all the same.
        if (has("getCloneItemStack")) ask("getCloneItemStack", "", 1, NONE, null, p -> state.getBlock().getCloneItemStack(level, AT, state));
        if (has("getDestroyProgress")) for (String held : List.of("", "iron_sword", "iron_axe", "iron_pickaxe")) { in = held.isEmpty() ? ItemStack.EMPTY : AskLoot.item(held); ask("getDestroyProgress", "", 1, NONE, null, p -> Watch.number(state.getDestroyProgress(p, level, AT) * 100)); }
        for (String held : List.of("", "iron_pickaxe", "iron_axe", "diamond_pickaxe+silk_touch:1", "shears")) {
            in = held.isEmpty() ? ItemStack.EMPTY : AskLoot.item(held);
            String told = held.contains("+") ? "silk=1" : "";
            if (has("playerDestroy")) ask("playerDestroy", told, 1, NONE, null, p -> { block.playerDestroy(level, p, AT, state, level.getBlockEntity(AT), p.getMainHandItem()); return null; });
            if (has("spawnAfterBreak")) ask("spawnAfterBreak", told, 2, NONE, null, p -> { state.spawnAfterBreak(level, AT, p.getMainHandItem(), true); return null; });
            if (has("getDrops")) for (int mode = 0; mode < (level.getBlockEntity(AT) instanceof Container ? 2 : 1); mode++) { full = mode == 1; ask("getDrops", told + (full ? " holds=1" : ""), 2, NONE, null, p -> state.getDrops(new LootParams.Builder(level).withParameter(LootContextParams.ORIGIN, Vec3.atCenterOf(AT)).withParameter(LootContextParams.TOOL, p.getMainHandItem()).withOptionalParameter(LootContextParams.THIS_ENTITY, p).withOptionalParameter(LootContextParams.BLOCK_ENTITY, level.getBlockEntity(AT)))); full = false; }
        }
        in = ItemStack.EMPTY;
        if (has("playerWillDestroy")) for (var g : List.of(GameType.SURVIVAL, GameType.CREATIVE)) for (int mode = 0; mode < (level.getBlockEntity(AT) instanceof Container ? 2 : 1); mode++) { full = mode == 1; ask("playerWillDestroy", "mode=" + g.getName() + (full ? " holds=1" : ""), 1, p -> p.gameMode.changeGameModeForPlayer(g), null, p -> block.playerWillDestroy(level, AT, state, p)); full = false; }
        if (has("onRemove")) for (int mode = 0; mode < (level.getBlockEntity(AT) instanceof Container ? 2 : 1); mode++) { full = mode == 1; ask("onRemove", "to=air" + (full ? " holds=1" : ""), 1, NONE, null, p -> level.setBlock(AT, Blocks.AIR.defaultBlockState(), 3)); full = false; }
        if (has("setPlacedBy")) ask("setPlacedBy", "", 1, NONE, null, p -> { block.setPlacedBy(level, AT, state, p, new ItemStack(block)); return null; });
    }

    static void others() throws Exception {
        if (has("entityInside")) for (String who : List.of("zombie", "player", "item", "arrow", "boat", "bee", "ravager")) for (boolean burns : new boolean[] { false, true }) {
            if (burns && !who.equals("arrow") && !who.equals("zombie")) continue;
            ask("entityInside", "who=" + who + (burns ? " burning=1" : ""), 1, NONE, p -> { var e = AskMobs.helper(EntityType.byString(who).orElseThrow(), 0.05, 0.1); if (e instanceof ItemEntity i) i.setItem(new ItemStack(Items.STONE)); if (burns) e.setRemainingFireTicks(100); e.setDeltaMovement(0.1, -0.3, 0.05); e.fallDistance = 3; return e; }, p -> { level.getBlockState(AT).entityInside(level, AT, Watch.beside); return null; });
        }
        for (String who : List.of("zombie", "player", "cow")) for (boolean soft : new boolean[] { false, true }) {
            java.util.function.Function<ServerPlayer, Entity> on = p -> { var e = AskMobs.helper(EntityType.byString(who).orElseThrow(), 0, 0); e.setPos(Watch.AT.x, Watch.AT.y + 1, Watch.AT.z); e.setDeltaMovement(0.1, -0.8, 0.05); e.setShiftKeyDown(soft); return e; };
            String told = "who=" + who + (soft ? " sneaks=1" : "");
            if (has("stepOn")) ask("stepOn", told, 1, NONE, on, p -> { block.stepOn(level, AT, state, Watch.beside); return null; });
            if (has("fallOn")) for (float far : new float[] { 1, 4, 12 }) ask("fallOn", told + " far=" + (int) far, far == 1 ? 2 : 1, NONE, on, p -> { block.fallOn(level, state, AT, Watch.beside, far); return null; });
            if (has("updateEntityAfterFallOn")) ask("updateEntityAfterFallOn", told, 1, NONE, on, p -> { block.updateEntityAfterFallOn(level, Watch.beside); return null; });
        }
        if (has("onProjectileHit")) for (String what : List.of("arrow", "snowball", "trident", "wind_charge", "small_fireball")) for (boolean burns : new boolean[] { false, true }) {
            if (burns && !what.equals("arrow")) continue;
            for (Direction face : List.of(Direction.NORTH, Direction.UP)) ask("onProjectileHit", "by=" + what + (burns ? " burning=1" : "") + " face=" + face.getName(), 1, NONE, p -> { var e = (Projectile) AskMobs.helper(EntityType.byString(what).orElseThrow(), 0, -0.8); e.setOwner(p); e.setDeltaMovement(0, 0, 1.5); if (burns) e.setRemainingFireTicks(100); return e; }, p -> { state.onProjectileHit(level, state, hit(face), (Projectile) Watch.beside); return null; });
        }
        if (has("onExplosionHit")) for (var how : Explosion.BlockInteraction.values()) if (how != Explosion.BlockInteraction.KEEP) for (int mode = 0; mode < (level.getBlockEntity(AT) instanceof Container ? 2 : 1); mode++) { full = mode == 1; ask("onExplosionHit", "how=" + how.name().toLowerCase(Locale.ROOT) + (full ? " holds=1" : ""), 2, NONE, null, p -> { var drops = new ArrayList<ItemStack>(); state.onExplosionHit(level, AT, new Explosion(level, null, Watch.AT.x + 1, Watch.AT.y, Watch.AT.z, 3, false, how), (s, at) -> drops.add(s)); return drops; }); full = false; }
        if (has("wasExploded")) ask("wasExploded", "", 2, NONE, null, p -> { block.wasExploded(level, AT, new Explosion(level, null, Watch.AT.x + 1, Watch.AT.y, Watch.AT.z, 3, false, Explosion.BlockInteraction.DESTROY)); return null; });
        if (has("triggerEvent")) for (int id = 0; id < 3; id++) for (int with : new int[] { 0, 1, 3 }) { int a = id; ask("triggerEvent", "event=" + id + "," + with, 1, NONE, null, p -> state.triggerEvent(level, AT, a, with)); }
        if (has("placeLiquid")) for (var f : List.of(Fluids.WATER, Fluids.LAVA)) if (block instanceof LiquidBlockContainer c) ask("placeLiquid", "fluid=" + BuiltInRegistries.FLUID.getKey(f).getPath(), 1, NONE, null, p -> c.canPlaceLiquid(p, level, AT, state, f) + "," + c.placeLiquid(level, AT, state, f.defaultFluidState()));
        if (has("pickupBlock") && block instanceof BucketPickup b) ask("pickupBlock", "", 1, NONE, null, p -> b.pickupBlock(p, level, AT, state));
        if (has("canBeReplaced")) {
            var yes = new ArrayList<String>();
            for (var f : List.of(Fluids.WATER, Fluids.LAVA)) if (state.canBeReplaced(f)) yes.add(BuiltInRegistries.FLUID.getKey(f).getPath());
            Scene.question("block-canBeReplaced/" + name, "state=" + Scene.id(state) + " by=water,lava", "yes=" + (yes.isEmpty() ? "none" : String.join(",", yes)));
        }
        if (has("handlePrecipitation")) for (var kind : List.of(Biome.Precipitation.RAIN, Biome.Precipitation.SNOW)) ask("handlePrecipitation", "falls=" + kind.getSerializedName(), 2, NONE, null, p -> { block.handlePrecipitation(state, level, AT, kind); return null; });
        if (block instanceof Fallable f) {
            java.util.function.Function<ServerPlayer, Entity> falls = p -> { var e = new FallingBlockEntity(EntityType.FALLING_BLOCK, level); Vanilla.set(FallingBlockEntity.class, e, "blockState", state); e.setUUID(new UUID(8, 3)); e.setPos(Watch.AT); e.fallDistance = 5; level.addFreshEntity(e); return e; };
            if (has("onLand")) for (var into : List.of(Blocks.AIR, Blocks.WATER)) ask("onLand", "into=" + Scene.name(into), 1, NONE, falls, p -> { f.onLand(level, AT, state, into.defaultBlockState(), (FallingBlockEntity) Watch.beside); return null; });
            if (has("onBrokenAfterFall")) ask("onBrokenAfterFall", "", 1, NONE, falls, p -> { f.onBrokenAfterFall(level, AT, (FallingBlockEntity) Watch.beside); return null; });
        }
    }

    static void meal() throws Exception {
        if (!(block instanceof BonemealableBlock b)) return;
        ask("performBonemeal", "asked=takes", 1, NONE, null, p -> b.isValidBonemealTarget(level, AT, state));
        if (!b.isValidBonemealTarget(level, AT, state)) return;
        ask("performBonemeal", "asked=works", 2, NONE, null, p -> b.isBonemealSuccess(level, level.random, AT, state));
        ask("performBonemeal", "", 4, NONE, null, p -> { b.performBonemeal(level, level.random, AT, state); return null; });
    }

    /** With its other half, where it has two. */
    static Scene stand(BlockState s, BlockState ground) {
        var at = new Scene().fill(-4, -1, -4, 4, -1, 4, ground).put(0, 0, 0, s);
        if (s.hasProperty(BlockStateProperties.DOUBLE_BLOCK_HALF)) { boolean low = s.getValue(BlockStateProperties.DOUBLE_BLOCK_HALF) == DoubleBlockHalf.LOWER; at.put(0, low ? 1 : -1, 0, s.setValue(BlockStateProperties.DOUBLE_BLOCK_HALF, low ? DoubleBlockHalf.UPPER : DoubleBlockHalf.LOWER)); }
        if (s.getBlock() instanceof BedBlock) { boolean head = s.getValue(BedBlock.PART) == BedPart.HEAD; Direction to = head ? s.getValue(BedBlock.FACING).getOpposite() : s.getValue(BedBlock.FACING); at.put(to.getStepX(), 0, to.getStepZ(), s.setValue(BedBlock.PART, head ? BedPart.FOOT : BedPart.HEAD)); }
        return at;
    }

    public static void main(String[] args) throws Exception { run("blocks", args); }
    /** What each block is (AskProperties), what hands do to it, or (AskTouches) what mobs, shots, blasts, rain, falls and bone meal do. */
    static void run(String family, String[] args) throws Exception {
        boolean touches = family.equals("touches"), is = family.equals("properties");
        Vanilla.boot(Path.of(System.getProperty("java.io.tmpdir"), "world"));
        AT = Scene.MID; in = ItemStack.EMPTY;
        level = AskItems.level = AskMobs.level = Scene.level;
        // Hands and touches take minutes: each of `-Dpart=<n>/<of>` runs asks its share of the blocks.
        int[] part = Arrays.stream(System.getProperty("part", "0/1").split("/")).mapToInt(Integer::parseInt).toArray();
        String file = family + (part[1] == 1 ? "" : "-" + part[0]);
        Scene.open(file, args[0]);
        Watch.listen(); Watch.deep = true;
        Scene.lights = false;
        String only = args.length > 1 ? args[1] : "";
        for (Block b : BuiltInRegistries.BLOCK) {
            block = b; name = Scene.name(b);
            if (!name.contains(only) || BuiltInRegistries.BLOCK.getId(b) % part[1] != part[0]) continue;
            state = b.defaultBlockState();
            if (is) { whatItIs(); continue; }
            for (BlockState s : AskBlockUpdates.states(b)) {
                state = s;
                if (b == Blocks.MOVING_PISTON && s != b.defaultBlockState()) break;
                Scene.lights = false;
                try { Scene.flat(4, 6); stand(s, Blocks.STONE.defaultBlockState()).lay(); if (touches) others(); else hands(); }
                catch (Throwable e) { System.out.println("vanilla fails on " + s + ": " + e); }
                if (!touches) continue;
                if (b instanceof BonemealableBlock) Scene.flat(6, 38);
                Scene.lights = true; // many a plant asks how light it is
                if (b instanceof BonemealableBlock) for (BlockState g : List.of(Blocks.GRASS_BLOCK.defaultBlockState(), Blocks.NETHERRACK.defaultBlockState(), Blocks.SAND.defaultBlockState(), Blocks.WARPED_NYLIUM.defaultBlockState())) {
                    if (g.getBlock() != Blocks.GRASS_BLOCK && !(b instanceof FungusBlock || b instanceof NyliumBlock || b instanceof NetherrackBlock || b instanceof BambooStalkBlock || b instanceof BambooSaplingBlock || b instanceof SeagrassBlock || b instanceof RootsBlock)) continue;
                    stand(s, g).lay(); meal();
                    // Under water, where some of them live.
                    if (g.getBlock() == Blocks.SAND) { stand(s, g).fill(1, 0, -1, 1, 1, 1, Blocks.WATER.defaultBlockState()).put(0, 1, 0, Blocks.WATER.defaultBlockState()).lay(); meal(); }
                }
            }
        }
        Watch.refused.entrySet().stream().sorted((a, b) -> b.getValue() - a.getValue()).limit(40).forEach(e -> System.out.println("vanilla cannot: " + e.getValue() + "x " + e.getKey()));
        System.out.println(Watch.unsteady + " values hang on dice no seed reaches");
        Scene.close(file);
        Runtime.getRuntime().halt(0);
    }
}
