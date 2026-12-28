import com.mojang.authlib.GameProfile;
import java.nio.file.Path;
import java.util.*;
import java.util.stream.Collectors;
import net.minecraft.core.BlockPos;
import net.minecraft.core.component.DataComponents;
import net.minecraft.core.registries.*;
import net.minecraft.resources.*;
import net.minecraft.server.level.*;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.damagesource.DamageSource;
import net.minecraft.world.entity.*;
import net.minecraft.world.entity.animal.FrogVariant;
import net.minecraft.world.entity.animal.frog.Frog;
import net.minecraft.world.entity.monster.*;
import net.minecraft.world.entity.projectile.*;
import net.minecraft.world.entity.raid.*;
import net.minecraft.world.item.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.*;
import net.minecraft.world.level.storage.loot.*;
import net.minecraft.world.level.storage.loot.parameters.*;
import net.minecraft.world.phys.Vec3;

/** What each of the game's loot tables gives: vanilla's own tables, rolled by its own `LootTable.getRandomItems`.
 *  A question is `Q loot-table/<path> name=value …`, where what is not said is not so; its answer the stacks in the order they fall. */
final class AskLoot {
    static ServerPlayer player;
    static String table;
    static LootTable rolled;
    /** Answers this table has given, and how it was asked for them. */
    static final Set<String> given = new HashSet<>();
    static final List<String[]> kept = new ArrayList<>();
    static final Set<String> asked = new HashSet<>();

    public static void main(String[] args) throws Exception {
        Vanilla.boot(Path.of(System.getProperty("java.io.tmpdir"), "world"));
        Scene.open("loot", args[0]);
        System.out.println("the level's seed is " + Scene.level.getSeed());
        player = new ServerPlayer(Vanilla.server, Scene.level, new GameProfile(new UUID(1, 2), "asked"), ClientInformation.createDefault());
        player.setPos(Vec3.atCenterOf(Scene.MID));
        Map<ResourceLocation, List<Block>> of = BuiltInRegistries.BLOCK.stream().collect(Collectors.groupingBy(b -> b.getLootTable().location()));
        var never = new ArrayList<String>();
        for (ResourceLocation id : new TreeSet<>(Vanilla.server.reloadableRegistries().getKeys(Registries.LOOT_TABLE))) {
            table = id.getPath();
            rolled = Vanilla.server.reloadableRegistries().getLootTable(ResourceKey.create(Registries.LOOT_TABLE, id));
            given.clear(); kept.clear(); asked.clear();
            if (table.startsWith("blocks/")) for (Block b : of.getOrDefault(id, List.of())) block(b); else others();
            // A table that never gives a thing is one no server can get wrong: it is named here and not asked.
            if (kept.stream().allMatch(k -> k[1].isEmpty())) { never.add(table); continue; }
            for (String[] k : kept) Scene.question("loot-table/" + table, k[0], k[1]);
        }
        System.out.println(never.size() + " tables never give anything: " + never);
        Scene.close("loot");
        System.exit(0);
    }

    /** The first answer to a way of asking, then every seed whose answer this table has not given yet; and last its own dice, twice. */
    static void ask(String told, LootParams params) {
        // A block gives one of a few things. Chests, mobs and gifts may give a hundred, some of them once in hundreds of rolls.
        boolean block = table.startsWith("blocks/");
        for (int n = 0, more = 0, most = block ? 4 : 12; n < (block ? 24 : given.size() < 2 ? 4000 : 200) && more < most; n++) {
            long seed = Scene.seed(n);
            String said = stacks(rolled.getRandomItems(params, seed));
            if (n > 0 && given.contains(said)) continue;
            given.add(said); more++;
            keep("seed=" + seed + told, said);
        }
        if (asked.stream().anyMatch(a -> a.startsWith("seed=0"))) return;
        Scene.level.getRandomSequences().reset(ResourceLocation.withDefaultNamespace(table));
        keep("seed=0" + told, stacks(rolled.getRandomItems(params)));
        keep("seed=0 again=1" + told, stacks(rolled.getRandomItems(params)));
    }
    static void keep(String how, String said) { if (asked.add(how)) kept.add(new String[] { how, said }); }

    // ---- how a table is asked ----

    static ItemStack item(String told) {
        if (told.isEmpty()) return ItemStack.EMPTY;
        String[] parts = told.split("\\+");
        var st = new ItemStack(BuiltInRegistries.ITEM.get(ResourceLocation.withDefaultNamespace(parts[0])));
        for (int i = 1; i < parts.length; i++) {
            String[] e = parts[i].split(":");
            st.enchant(Vanilla.registries.registryOrThrow(Registries.ENCHANTMENT).getHolderOrThrow(ResourceKey.create(Registries.ENCHANTMENT, ResourceLocation.withDefaultNamespace(e[0]))), Integer.parseInt(e[1]));
        }
        return st;
    }
    static LootParams.Builder here() { return new LootParams.Builder(Scene.level).withParameter(LootContextParams.ORIGIN, Vec3.atCenterOf(Scene.MID)); }

    static final List<String> TOOLS = List.of("", "diamond_pickaxe+silk_touch:1", "shears", "diamond_pickaxe", "diamond_pickaxe+fortune:1", "diamond_pickaxe+fortune:2", "diamond_pickaxe+fortune:3", "diamond_hoe", "diamond_sword", "diamond_shovel");

    static void block(Block b) throws Exception {
        var states = states(b);
        for (int s = 0; s < states.size(); s++) for (int t = 0; t < (s < 3 ? TOOLS.size() : 2); t++) broken(states.get(s), TOOLS.get(t), 0, true);
        broken(states.get(0), "", 4, true); broken(states.get(0), "", 1.5f, true); broken(states.get(0), "", 0, false);
        if (states.size() > 1) broken(states.get(states.size() - 1), "", 4, false);
    }
    /** A block's own state, then one for each other value of each of its properties, then a few of all of them mixed. */
    static List<BlockState> states(Block b) {
        var out = new LinkedHashSet<BlockState>();
        BlockState own = b.defaultBlockState();
        out.add(own);
        for (Property<?> p : own.getProperties()) for (BlockState s : b.getStateDefinition().getPossibleStates()) {
            boolean only = !s.getValue(p).equals(own.getValue(p));
            for (Property<?> q : own.getProperties()) if (q != p && !s.getValue(q).equals(own.getValue(q))) only = false;
            if (only) out.add(s);
        }
        var any = b.getStateDefinition().getPossibleStates();
        var dice = new Random(b.getDescriptionId().hashCode());
        for (int i = 0; i < 6; i++) out.add(any.get(dice.nextInt(any.size())));
        return List.copyOf(out);
    }
    static void broken(BlockState s, String tool, float blast, boolean who) {
        BlockState above = Blocks.AIR.defaultBlockState(), below = above;
        // Half of a tall plant asks whether the other half is there: it is when somebody breaks it, and not when nobody does.
        if (who && s.hasProperty(BlockStateProperties.DOUBLE_BLOCK_HALF)) {
            if (s.getValue(BlockStateProperties.DOUBLE_BLOCK_HALF) == DoubleBlockHalf.LOWER) above = s.setValue(BlockStateProperties.DOUBLE_BLOCK_HALF, DoubleBlockHalf.UPPER);
            else below = s.setValue(BlockStateProperties.DOUBLE_BLOCK_HALF, DoubleBlockHalf.LOWER);
        }
        for (var at : Map.of(Scene.MID, s, Scene.MID.above(), above, Scene.MID.below(), below).entrySet()) Scene.level.setBlock(at.getKey(), at.getValue(), Scene.QUIET);
        var p = here().withParameter(LootContextParams.BLOCK_STATE, s).withParameter(LootContextParams.TOOL, item(tool));
        if (blast > 0) p.withParameter(LootContextParams.EXPLOSION_RADIUS, blast);
        if (who) p.withParameter(LootContextParams.THIS_ENTITY, player);
        String told = " block=" + Block.getId(s) + (above.isAir() ? "" : " above=" + Block.getId(above)) + (below.isAir() ? "" : " below=" + Block.getId(below))
            + (tool.isEmpty() ? "" : " tool=" + tool) + (blast > 0 ? " blast=" + blast : "") + (who ? "" : " nobody=1");
        ask(told, p.create(LootContextParamSets.BLOCK));
    }

    static final List<String> WEAPONS = List.of("", "diamond_sword+looting:1", "diamond_sword+looting:2", "diamond_sword+looting:3");

    static void others() {
        var set = rolled.getParamSet();
        if (set == LootContextParamSets.ENTITY) {
            for (Entity e : who(table.split("/")[1])) mob(e);
            return;
        }
        for (float luck : new float[] { 0, 1, 3, -1 }) {
            String told = luck == 0 ? "" : " luck=" + luck;
            if (set == LootContextParamSets.FISHING) {
                for (boolean open : new boolean[] { true, false }) {
                    var hook = new FishingHook(player, Scene.level, 0, 0);
                    Vanilla.set(FishingHook.class, hook, "openWater", open);
                    ask(told + (open ? " open=1" : ""), here().withLuck(luck).withParameter(LootContextParams.TOOL, item("fishing_rod")).withParameter(LootContextParams.THIS_ENTITY, hook).create(set));
                }
                continue;
            }
            var p = (set.isAllowed(LootContextParams.ORIGIN) ? here() : new LootParams.Builder(Scene.level)).withLuck(luck);
            if (set.getRequired().contains(LootContextParams.THIS_ENTITY)) p.withParameter(LootContextParams.THIS_ENTITY, player);
            if (set.getRequired().contains(LootContextParams.TOOL)) p.withParameter(LootContextParams.TOOL, ItemStack.EMPTY);
            ask(told, p.create(set));
        }
    }

    /** The dead: one of the kind, and each way of being it that a table asks about. */
    static List<Entity> who(String kind) {
        var type = EntityType.byString("minecraft:" + kind).orElseThrow();
        if (type == EntityType.PLAYER) return List.of(player);
        var out = new ArrayList<Entity>();
        out.add(type.create(Scene.level));
        if (out.get(0) instanceof Slime) for (int size : new int[] { 1, 2, 4 }) {
            var s = (Slime) type.create(Scene.level); s.setSize(size, true);
            if (size == 1) out.set(0, s); else out.add(s);
        }
        if (out.get(0) instanceof Raider) {
            var r = (Raider) type.create(Scene.level);
            r.setItemSlot(EquipmentSlot.HEAD, Raid.getLeaderBannerInstance(Vanilla.registries.lookupOrThrow(Registries.BANNER_PATTERN)));
            r.setPatrolLeader(true);
            out.add(r);
        }
        return out;
    }

    static void mob(Entity dead) {
        var from = Scene.level.damageSources();
        String is = (dead instanceof Slime s ? " size=" + s.getSize() : "") + (dead instanceof Raider r && r.isCaptain() ? " captain=1" : "");
        kill(dead, is, from.generic(), null);
        for (String w : WEAPONS) {
            var by = new ServerPlayer(Vanilla.server, Scene.level, new GameProfile(new UUID(1, 3), "killer"), ClientInformation.createDefault());
            by.setItemInHand(InteractionHand.MAIN_HAND, item(w));
            kill(dead, is + " by=player direct=1" + (w.isEmpty() ? "" : " weapon=" + w), from.playerAttack(by), by);
            if (w.isEmpty()) kill(dead, is + " by=player", from.arrow(new Arrow(Scene.level, by, new ItemStack(Items.ARROW), null), by), by);
        }
        dead.setRemainingFireTicks(200);
        if (dead.isOnFire()) kill(dead, is + " fire=1", from.onFire(), null);
        if (dead.isOnFire()) kill(dead, is + " fire=1 by=player direct=1", from.playerAttack(player), player);
        dead.setRemainingFireTicks(0);
        var skeleton = EntityType.SKELETON.create(Scene.level);
        kill(dead, is + " by=skeleton", from.arrow(new Arrow(Scene.level, skeleton, new ItemStack(Items.ARROW), null), skeleton), null);
        kill(dead, is + " by=zombie direct=1", from.mobAttack(EntityType.ZOMBIE.create(Scene.level)), null);
        kill(dead, is + " lightning=1", from.lightningBolt(), null);
        if (dead instanceof MagmaCube) for (var v : List.of(FrogVariant.TEMPERATE, FrogVariant.WARM, FrogVariant.COLD)) {
            var frog = EntityType.FROG.create(Scene.level);
            frog.setVariant(BuiltInRegistries.FROG_VARIANT.getHolderOrThrow(v));
            kill(dead, is + " by=frog direct=1 frog=" + v.location().getPath(), from.mobAttack(frog), null);
        }
    }
    static void kill(Entity dead, String told, DamageSource source, ServerPlayer by) {
        var p = here().withParameter(LootContextParams.THIS_ENTITY, dead).withParameter(LootContextParams.DAMAGE_SOURCE, source)
            .withOptionalParameter(LootContextParams.ATTACKING_ENTITY, source.getEntity()).withOptionalParameter(LootContextParams.DIRECT_ATTACKING_ENTITY, source.getDirectEntity());
        if (by != null) p.withParameter(LootContextParams.LAST_DAMAGE_PLAYER, by);
        ask(told, p.create(LootContextParamSets.ENTITY));
    }

    // ---- what it gave ----

    /** `item*count[what it carries]` for each stack, in the order they fall. */
    static String stacks(List<ItemStack> all) {
        return all.stream().filter(s -> !s.isEmpty()).map(s -> BuiltInRegistries.ITEM.getKey(s.getItem()).getPath() + "*" + s.getCount() + carries(s)).collect(Collectors.joining(" "));
    }
    static String carries(ItemStack st) {
        var out = new TreeSet<String>();
        for (var e : st.getComponentsPatch().entrySet()) {
            var type = e.getKey();
            // A book made an enchanted one is told to have lost what only books have.
            if (e.getValue().isEmpty()) continue;
            if (type == DataComponents.DAMAGE) { if (st.getDamageValue() > 0) out.add("damage=" + st.getDamageValue()); }
            else if (type == DataComponents.ENCHANTMENTS || type == DataComponents.STORED_ENCHANTMENTS) {
                var list = (net.minecraft.world.item.enchantment.ItemEnchantments) e.getValue().get();
                if (!list.isEmpty()) out.add("enchants=" + list.entrySet().stream().map(x -> x.getKey().unwrapKey().get().location().getPath() + ":" + x.getIntValue()).sorted().collect(Collectors.joining(",")));
            }
            else if (type == DataComponents.POTION_CONTENTS && st.get(DataComponents.POTION_CONTENTS).potion().isPresent()) out.add("potion=" + st.get(DataComponents.POTION_CONTENTS).potion().get().unwrapKey().get().location().getPath());
            else if (type == DataComponents.SUSPICIOUS_STEW_EFFECTS) out.add("stew=" + st.get(DataComponents.SUSPICIOUS_STEW_EFFECTS).effects().stream().map(x -> x.effect().unwrapKey().get().location().getPath() + ":" + x.duration()).collect(Collectors.joining(",")));
            else if (type == DataComponents.TRIM) out.add("trim=" + (nth(Registries.TRIM_MATERIAL, st.get(DataComponents.TRIM).material()) + 1) + ":" + (nth(Registries.TRIM_PATTERN, st.get(DataComponents.TRIM).pattern()) + 1));
            else out.add(BuiltInRegistries.DATA_COMPONENT_TYPE.getKey(type).getPath() + "=" + value(type, e.getValue().get()));
        }
        return out.isEmpty() ? "" : "[" + String.join(";", out) + "]";
    }
    /** Where a thing stands in its registry, which is the number the client is told. */
    static <T> int nth(ResourceKey<net.minecraft.core.Registry<T>> of, net.minecraft.core.Holder<T> what) { return Vanilla.registries.registryOrThrow(of).getId(what.value()); }
    /** A component as it is saved, in the words `/data get` has for it, with no spaces. */
    @SuppressWarnings({ "unchecked", "rawtypes" })
    static String value(net.minecraft.core.component.DataComponentType type, Object v) {
        var saved = (net.minecraft.nbt.Tag) type.codecOrThrow().encodeStart(Vanilla.registries.createSerializationContext(net.minecraft.nbt.NbtOps.INSTANCE), v).getOrThrow();
        return new net.minecraft.nbt.TextComponentTagVisitor("").visit(saved).getString().replace(' ', '_');
    }
}
