import java.nio.file.Path;
import java.util.*;
import java.util.stream.*;
import net.minecraft.advancements.*;
import net.minecraft.core.*;
import net.minecraft.core.registries.*;
import net.minecraft.resources.*;
import net.minecraft.server.level.*;
import net.minecraft.server.*;
import net.minecraft.stats.*;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.damagesource.DamageSource;
import net.minecraft.world.effect.*;
import net.minecraft.world.entity.*;
import net.minecraft.world.entity.animal.Animal;
import net.minecraft.world.entity.npc.*;
import net.minecraft.world.entity.projectile.*;
import net.minecraft.world.item.*;
import net.minecraft.world.level.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.levelgen.structure.*;
import net.minecraft.world.phys.*;

/** What a player is told they have done. Things happen to somebody who has done nothing yet, and vanilla says which steps that was:
 *  `Q advancement-trigger/<trigger>+advancement-step/<advancement>~<step>+… event=<trigger> …`, the words after it saying what happened; the answer is
 *  every step it was, `done=<advancement>~<step>,…`. The things are not chosen for a step: they are every item, recipe, creature, biome, block and so on there is.
 *  Then each step is given by itself (`asked=given`), and what comes of it is said. Statistics the same way: what each act counts as. */
final class AskProgress {
    static ServerLevel level;
    static ServerPlayer hero;
    static BlockPos AT;
    interface Ready { void now() throws Exception; }
    static final Ready NONE = () -> {};
    static final Set<String> had = new HashSet<>();
    static final Map<String, Integer> empty = new HashMap<>();
    static String word(String s) { return s.replace(' ', '~'); }

    static void hero() { hero = (ServerPlayer) AskMobs.make(EntityType.PLAYER, 1, 0, 0); Vanilla.server.getPlayerList().getPlayers().add(hero); }
    static void gone() { Vanilla.server.getPlayerList().getPlayers().clear(); hero = null; AskHolders.again(); }
    @SuppressWarnings("unchecked") static List<String> done() {
        var p = hero.getAdvancements(); var out = new ArrayList<String>();
        for (var a : List.copyOf((Set<AdvancementHolder>) Vanilla.get(PlayerAdvancements.class, p, "progressChanged"))) for (String c : p.getOrStartProgress(a).getCompletedCriteria()) out.add(a.id().getPath() + " " + c);
        Collections.sort(out); return out;
    }
    @SuppressWarnings("unchecked") static void undo() {
        var p = hero.getAdvancements(); var set = (Set<AdvancementHolder>) Vanilla.get(PlayerAdvancements.class, p, "progressChanged");
        for (var a : List.copyOf(set)) for (String c : List.copyOf((Collection<String>) p.getOrStartProgress(a).getCompletedCriteria())) p.revoke(a, c);
        set.clear();
    }
    /** Something happens; `first` is what has to be so before, and does not count. */
    static void event(String trigger, String told, Ready first, Ready act) {
        List<String> steps = null;
        try {
            for (int n = 0; n < 2; n++) {
                hero(); undo(); first.now(); undo(); AskMobs.dice(hero, 1); act.now();
                var now = done(); undo(); gone();
                if (steps != null && !steps.equals(now)) { System.out.println("wavers: " + trigger + " " + told); return; }
                steps = now;
            }
        } catch (Throwable t) { if (hero != null) { undo(); gone(); } Watch.refused.merge(trigger + ": " + t.getClass().getSimpleName() + " " + String.valueOf(t.getMessage()).split("\n")[0], 1, Integer::sum); return; }
        // What nothing comes of is asked a dozen times for each trigger, not for each thing there is.
        if (steps.isEmpty() && empty.merge(trigger, 1, Integer::sum) > 12) return;
        had.addAll(steps);
        try { Scene.question("advancement-trigger/" + trigger + steps.stream().map(s -> "+advancement-step/" + word(s)).collect(Collectors.joining()), "event=" + trigger + (told.isEmpty() ? "" : " " + told), "done=" + (steps.isEmpty() ? "none" : steps.stream().map(AskProgress::word).collect(Collectors.joining(",")))); }
        catch (java.io.IOException e) { throw new RuntimeException(e); }
    }
    static void event(String trigger, String told, Ready act) { event(trigger, told, NONE, act); }
    static ItemStack item(String n) { return AskLoot.item(n); }
    static void hold(ItemStack s) { hero.setItemInHand(InteractionHand.MAIN_HAND, s); }
    static <T> List<Holder.Reference<T>> all(Registry<T> r) { return r.holders().sorted(Comparator.comparing(h -> h.key().location().toString())).toList(); }
    static String name(Holder<?> h) { return h.unwrapKey().orElseThrow().location().getPath(); }
    static Entity made(EntityType<?> t, double x) { return AskMobs.helper(t, x, 0); }
    static void set(int x, int y, int z, BlockState s) { level.setBlock(AT.offset(x, y, z), s, Scene.QUIET); }

    static void events() throws Exception {
        var items = all(BuiltInRegistries.ITEM).stream().filter(h -> h.value() != Items.AIR).toList();
        for (var i : items) event("inventory_changed", "has=" + name(i), () -> { var s = new ItemStack(i.value()); hero.getInventory().setItem(0, s); CriteriaTriggers.INVENTORY_CHANGED.trigger(hero, hero.getInventory(), s); });
        for (String set : List.of("netherite", "diamond", "iron", "leather")) event("inventory_changed", "has=" + Stream.of("helmet", "chestplate", "leggings", "boots").map(p -> set + "_" + p).collect(Collectors.joining(",")), () -> { int n = 0; ItemStack last = null; for (String p : List.of("helmet", "chestplate", "leggings", "boots")) hero.getInventory().setItem(n++, last = item(set + "_" + p)); CriteriaTriggers.INVENTORY_CHANGED.trigger(hero, hero.getInventory(), last); });
        for (var r : Vanilla.server.getRecipeManager().getRecipes().stream().sorted(Comparator.comparing(r -> r.id().toString())).toList()) {
            event("recipe_unlocked", "recipe=" + r.id().getPath(), () -> CriteriaTriggers.RECIPE_UNLOCKED.trigger(hero, r));
            var of = r.value().getIngredients().stream().filter(i -> !i.isEmpty()).map(i -> i.getItems()[0].copy()).toList();
            for (String t : List.of("recipe_crafted", "crafter_recipe_crafted")) event(t, "recipe=" + r.id().getPath() + " of=" + of.stream().map(Watch::stack).collect(Collectors.joining(",")), () -> (t.startsWith("crafter") ? CriteriaTriggers.CRAFTER_RECIPE_CRAFTED : CriteriaTriggers.RECIPE_CRAFTED).trigger(hero, r.id(), of));
        }
        event("recipe_crafted", "recipe=decorated_pot of=angler_pottery_sherd,brick,brick,heart_pottery_sherd", () -> CriteriaTriggers.RECIPE_CRAFTED.trigger(hero, ResourceLocation.parse("decorated_pot"), List.of(item("angler_pottery_sherd"), item("brick"), item("brick"), item("heart_pottery_sherd"))));
        event("recipe_crafted", "recipe=decorated_pot of=angler_pottery_sherd,archer_pottery_sherd,arms_up_pottery_sherd,heart_pottery_sherd", () -> CriteriaTriggers.RECIPE_CRAFTED.trigger(hero, ResourceLocation.parse("decorated_pot"), List.of(item("angler_pottery_sherd"), item("archer_pottery_sherd"), item("arms_up_pottery_sherd"), item("heart_pottery_sherd"))));
        kills(); places(items);
        for (var i : items) {
            event("consume_item", "item=" + name(i), () -> CriteriaTriggers.CONSUME_ITEM.trigger(hero, new ItemStack(i.value())));
            event("filled_bucket", "item=" + name(i), () -> CriteriaTriggers.FILLED_BUCKET.trigger(hero, new ItemStack(i.value())));
            event("fishing_rod_hooked", "caught=" + name(i), () -> CriteriaTriggers.FISHING_ROD_HOOKED.trigger(hero, item("fishing_rod"), new FishingHook(hero, level, 0, 0), List.of(new ItemStack(i.value()))));
            event("shot_crossbow", "item=" + name(i), () -> CriteriaTriggers.SHOT_CROSSBOW.trigger(hero, new ItemStack(i.value())));
            event("used_totem", "item=" + name(i), () -> CriteriaTriggers.USED_TOTEM.trigger(hero, new ItemStack(i.value())));
            event("enchanted_item", "item=" + name(i) + " levels=1", () -> CriteriaTriggers.ENCHANTED_ITEM.trigger(hero, new ItemStack(i.value()), 1));
        }
        for (var t : Vanilla.server.reloadableRegistries().getKeys(Registries.LOOT_TABLE).stream().sorted().toList()) event("player_generates_container_loot", "table=" + t.getPath(), () -> CriteriaTriggers.GENERATE_LOOT.trigger(hero, ResourceKey.create(Registries.LOOT_TABLE, t)));
        beings();
        for (var p : all(BuiltInRegistries.POTION)) event("brewed_potion", "potion=" + name(p), () -> CriteriaTriggers.BREWED_POTION.trigger(hero, p));
        var worlds = List.of(Level.OVERWORLD, Level.NETHER, Level.END);
        for (var a : worlds) for (var b : worlds) if (a != b) event("changed_dimension", "from=" + a.location().getPath() + " to=" + b.location().getPath(), () -> CriteriaTriggers.CHANGED_DIMENSION.trigger(hero, a, b));
        for (int n = 0; n <= 4; n++) { int k = n; event("construct_beacon", "levels=" + n, () -> CriteriaTriggers.CONSTRUCT_BEACON.trigger(hero, k)); }
        for (int n : new int[] { 0, 5, 7, 20, 50, 51, 200, 400, 7001 }) {
            Vec3 from = new Vec3(AT.getX() + 0.5 + n, AT.getY(), AT.getZ() + 0.5), up = new Vec3(AT.getX() + 0.5, AT.getY() + n, AT.getZ() + 0.5);
            event("nether_travel", "far=" + n, () -> CriteriaTriggers.NETHER_TRAVEL.trigger(hero, from)); event("levitation", "up=" + n + " ticks=100", () -> CriteriaTriggers.LEVITATION.trigger(hero, up.add(0, -2 * n, 0), 100));
            event("fall_after_explosion", "up=" + n + " by=wind_charge", () -> CriteriaTriggers.FALL_AFTER_EXPLOSION.trigger(hero, up, AskMobs.make(EntityType.WIND_CHARGE, 3, 1, 0)));
            event("ride_entity_in_lava", "far=" + n + " rides=strider", () -> hero.startRiding(made(EntityType.STRIDER, 0), true), () -> CriteriaTriggers.RIDE_ENTITY_IN_LAVA_TRIGGER.trigger(hero, from));
        }
        for (int y : new int[] { 318, 200, 0, -59, -64 }) for (int up : new int[] { 100, 379, 400 }) event("fall_from_height", "height=" + y + " from=" + up + "-higher", () -> hero.setPos(AT.getX() + 0.5, y, AT.getZ() + 0.5), () -> CriteriaTriggers.FALL_FROM_HEIGHT.trigger(hero, new Vec3(AT.getX() + 0.5, y + up, AT.getZ() + 0.5)));
        for (int n : new int[] { 0, 1, 15 }) for (int far : new int[] { 0, 29, 30, 60 }) event("target_hit", "signal=" + n + " from=" + far, () -> { var a = AskMobs.make(EntityType.ARROW, 3, 1, 0); ((Projectile) a).setOwner(hero); hero.setPos(AT.getX() + 0.5 + far, AT.getY(), AT.getZ() + 0.5); }, () -> CriteriaTriggers.TARGET_BLOCK_HIT.trigger(hero, AskMobs.made.getLast(), Vec3.atCenterOf(AT), n));
        event("tick", "", () -> CriteriaTriggers.TICK.trigger(hero)); event("slept_in_bed", "", () -> CriteriaTriggers.SLEPT_IN_BED.trigger(hero)); event("hero_of_the_village", "", () -> CriteriaTriggers.RAID_WIN.trigger(hero)); event("voluntary_exile", "", () -> CriteriaTriggers.RAID_OMEN.trigger(hero)); event("avoid_vibration", "", () -> CriteriaTriggers.AVOID_VIBRATION.trigger(hero));
        event("impossible", "", NONE);
        for (int far : new int[] { 1, 12, 13, 2000 }) event("used_ender_eye", "far=" + far, () -> CriteriaTriggers.USED_ENDER_EYE.trigger(hero, AT.offset(far, 0, 0)));
        for (int left : new int[] { 0, 1, 50 }) for (String i : List.of("warped_fungus_on_a_stick", "carrot_on_a_stick", "iron_sword")) for (String on : List.of("strider", "pig")) event("item_durability_changed", "item=" + i + " left=" + left + " rides=" + on, () -> hero.startRiding(made(EntityType.byString(on).orElseThrow(), 0), true), () -> CriteriaTriggers.ITEM_DURABILITY_CHANGED.trigger(hero, item(i), left));
        for (int bees : new int[] { 0, 2, 3 }) for (boolean silk : new boolean[] { false, true }) for (Block b : List.of(Blocks.BEE_NEST, Blocks.BEEHIVE)) event("bee_nest_destroyed", "block=" + Scene.name(b) + " bees=" + bees + (silk ? " silk=1" : ""), () -> CriteriaTriggers.BEE_NEST_DESTROYED.trigger(hero, b.defaultBlockState(), silk ? AskLoot.item("diamond_pickaxe+silk_touch:1") : item("diamond_pickaxe"), bees));
        for (var e : all(BuiltInRegistries.MOB_EFFECT)) event("effects_changed", "effects=" + name(e), () -> hero.forceAddEffect(new MobEffectInstance(e, 100), null), () -> CriteriaTriggers.EFFECTS_CHANGED.trigger(hero, null));
        var good = all(BuiltInRegistries.MOB_EFFECT); var brewed = new TreeSet<String>(); for (var p : BuiltInRegistries.POTION) for (var e : p.getEffects()) brewed.add(name(e.getEffect()));
        event("effects_changed", "effects=all", () -> { for (var e : good) hero.forceAddEffect(new MobEffectInstance(e, 100), null); }, () -> CriteriaTriggers.EFFECTS_CHANGED.trigger(hero, null));
        event("effects_changed", "effects=" + String.join(",", brewed), () -> { for (var e : good) if (brewed.contains(name(e))) hero.forceAddEffect(new MobEffectInstance(e, 100), null); }, () -> CriteriaTriggers.EFFECTS_CHANGED.trigger(hero, null));
        for (String by : List.of("warden", "zombie", "player")) event("effects_changed", "effects=darkness by=" + by, () -> hero.forceAddEffect(new MobEffectInstance(MobEffects.DARKNESS, 100), null), () -> CriteriaTriggers.EFFECTS_CHANGED.trigger(hero, by.equals("player") ? null : made(EntityType.byString(by).orElseThrow(), 2)));
    }
    static DamageSource by(String how, double far) {
        return switch (how) {
            case "hand" -> level.damageSources().playerAttack(hero);
            case "arrow" -> { var a = (AbstractArrow) AskMobs.make(EntityType.ARROW, 3, far, 0); a.setOwner(hero); yield level.damageSources().arrow(a, hero); }
            case "trident" -> { var a = new ThrownTrident(level, hero, item("trident")); yield level.damageSources().trident(a, hero); }
            case "fireball" -> { var a = (LargeFireball) AskMobs.make(EntityType.FIREBALL, 3, far, 0); a.setOwner(hero); yield level.damageSources().fireball(a, hero); }
            case "mace" -> { hold(item("mace")); yield level.damageSources().playerAttack(hero); }
            default -> level.damageSources().fall();
        };
    }
    static void kills() {
        for (var t : all(BuiltInRegistries.ENTITY_TYPE)) {
            if (t.value() == EntityType.PLAYER) continue;
            for (String how : List.of("hand", "arrow", "trident", "fireball", "fall")) for (int far : how.equals("arrow") ? new int[] { 2, 55 } : new int[] { 2 }) for (String c : List.of("player_killed_entity", "entity_killed_player", "kill_mob_near_sculk_catalyst", "player_hurt_entity", "entity_hurt_player")) {
                Entity[] it = { null }; DamageSource[] s = { null };
                event(c, "who=" + name(t) + " by=" + how + " far=" + far, () -> { it[0] = AskMobs.make(t.value(), 5, far, 0); s[0] = by(how, far); }, () -> { switch (c) {
                    case "player_killed_entity" -> CriteriaTriggers.PLAYER_KILLED_ENTITY.trigger(hero, it[0], s[0]); case "entity_killed_player" -> CriteriaTriggers.ENTITY_KILLED_PLAYER.trigger(hero, it[0], s[0]);
                    case "kill_mob_near_sculk_catalyst" -> CriteriaTriggers.KILL_MOB_NEAR_SCULK_CATALYST.trigger(hero, it[0], s[0]); case "player_hurt_entity" -> CriteriaTriggers.PLAYER_HURT_ENTITY.trigger(hero, it[0], s[0], 5, 5, false);
                    default -> CriteriaTriggers.ENTITY_HURT_PLAYER.trigger(hero, s[0], 5, 0, true); } });
            }
        }
        for (float hurt : new float[] { 5, 99, 100, 200 }) event("player_hurt_entity", "who=zombie by=mace much=" + (int) hurt, () -> CriteriaTriggers.PLAYER_HURT_ENTITY.trigger(hero, made(EntityType.ZOMBIE, 2), by("mace", 2), hurt, hurt, false));
        for (String at : List.of("body", "horse")) event("player_killed_entity", "who=pillager wears=ominous_banner", () -> { var p = (Mob) made(EntityType.PILLAGER, 2); p.setItemSlot(EquipmentSlot.HEAD, net.minecraft.world.entity.raid.Raid.getLeaderBannerInstance(Vanilla.registries.lookupOrThrow(Registries.BANNER_PATTERN))); }, () -> CriteriaTriggers.PLAYER_KILLED_ENTITY.trigger(hero, AskMobs.made.getLast(), by("hand", 2)));
        for (String who : List.of("phantom", "pillager", "zombie")) for (int n = 1; n < 6; n++) { int k = n; event("killed_by_crossbow", "who=" + who + "*" + n, () -> { var l = new ArrayList<Entity>(); for (int i = 0; i < k; i++) { AskMobs.called = new UUID(8, i); l.add(made(EntityType.byString(who).orElseThrow(), 1 + i)); } AskMobs.called = null; CriteriaTriggers.KILLED_BY_CROSSBOW.trigger(hero, l); }); }
        event("killed_by_crossbow", "who=zombie,skeleton,creeper,spider,cow", () -> CriteriaTriggers.KILLED_BY_CROSSBOW.trigger(hero, Stream.of(EntityType.ZOMBIE, EntityType.SKELETON, EntityType.CREEPER, EntityType.SPIDER, EntityType.COW).map(t -> made(t, 2)).toList()));
    }
    static void places(List<Holder.Reference<Item>> items) {
        for (var b : all(Vanilla.registries.registryOrThrow(Registries.BIOME))) event("location", "biome=" + name(b), () -> AskSpawns.biome(b), () -> CriteriaTriggers.LOCATION.trigger(hero));
        AskSpawns.biome(Vanilla.registries.registryOrThrow(Registries.BIOME).getHolderOrThrow(net.minecraft.world.level.biome.Biomes.PLAINS));
        for (int y : new int[] { -64, 0, 100, 319, 330 }) event("location", "height=" + y, () -> hero.setPos(AT.getX() + 0.5, y, AT.getZ() + 0.5), () -> CriteriaTriggers.LOCATION.trigger(hero));
        for (String boots : List.of("leather_boots", "iron_boots")) for (Block on : List.of(Blocks.POWDER_SNOW, Blocks.SOUL_SAND, Blocks.STONE)) event("location", "on=" + Scene.name(on) + " wears=" + boots, () -> { set(0, -1, 0, on.defaultBlockState()); hero.setItemSlot(EquipmentSlot.FEET, item(boots)); hero.setOnGround(true); }, () -> CriteriaTriggers.LOCATION.trigger(hero));
        // Inside each structure: one is said to stand here, a box about the scene's middle.
        for (var h : all(Vanilla.registries.registryOrThrow(Registries.STRUCTURE))) event("location", "in=" + name(h), () -> {
            var box = new BoundingBox(AT.getX() - 5, AT.getY() - 5, AT.getZ() - 5, AT.getX() + 5, AT.getY() + 5, AT.getZ() + 5); var c = level.getChunkAt(AT);
            var piece = new PoolElementStructurePiece(level.getStructureManager(), net.minecraft.world.level.levelgen.structure.pools.EmptyPoolElement.INSTANCE, AT, 0, Rotation.NONE, box, net.minecraft.world.level.levelgen.structure.templatesystem.LiquidSettings.IGNORE_WATERLOGGING);
            c.setAllStarts(Map.of(h.value(), new StructureStart(h.value(), c.getPos(), 1, new net.minecraft.world.level.levelgen.structure.pieces.PiecesContainer(List.of(piece))))); c.setAllReferences(new HashMap<>(Map.of(h.value(), new it.unimi.dsi.fastutil.longs.LongOpenHashSet(new long[] { c.getPos().toLong() }))));
        }, () -> { try { CriteriaTriggers.LOCATION.trigger(hero); } finally { var c = level.getChunkAt(AT); c.setAllStarts(new HashMap<>()); c.setAllReferences(new HashMap<>()); } });
        var tools = List.of("honeycomb", "compass", "glow_ink_sac", "brush", "iron_axe", "glass_bottle", "ender_eye", "bone_meal", "torchflower_seeds", "wheat_seeds", "respawn_anchor", "glowstone", "shears", "flint_and_steel", "water_bucket");
        for (var b : all(BuiltInRegistries.BLOCK)) {
            event("enter_block", "block=" + name(b), () -> CriteriaTriggers.ENTER_BLOCK.trigger(hero, b.value().defaultBlockState()));
            event("slide_down_block", "block=" + name(b), () -> CriteriaTriggers.HONEY_BLOCK_SLIDE.trigger(hero, b.value().defaultBlockState()));
            event("placed_block", "block=" + name(b), () -> set(1, 0, 0, b.value().defaultBlockState()), () -> CriteriaTriggers.PLACED_BLOCK.trigger(hero, AT.east(), new ItemStack(b.value())));
            event("default_block_use", "block=" + name(b), () -> set(1, 0, 0, b.value().defaultBlockState()), () -> CriteriaTriggers.DEFAULT_BLOCK_USE.trigger(hero, AT.east()));
            for (String t : tools) event("item_used_on_block", "block=" + name(b) + " item=" + t, () -> set(1, 0, 0, b.value().defaultBlockState()), () -> CriteriaTriggers.ITEM_USED_ON_BLOCK.trigger(hero, AT.east(), item(t)));
            event("any_block_use", "block=" + name(b) + " item=stick", () -> set(1, 0, 0, b.value().defaultBlockState()), () -> CriteriaTriggers.ANY_BLOCK_USE.trigger(hero, AT.east(), item("stick")));
            event("allay_drop_item_on_block", "block=" + name(b) + " item=cake", () -> set(1, 0, 0, b.value().defaultBlockState()), () -> CriteriaTriggers.ALLAY_DROP_ITEM_ON_BLOCK.trigger(hero, AT.east(), item("cake")));
        }
        for (int full : new int[] { 0, 1, 4 }) event("item_used_on_block", "block=respawn_anchor charge=" + full + " item=glowstone", () -> set(1, 0, 0, Blocks.RESPAWN_ANCHOR.defaultBlockState().setValue(RespawnAnchorBlock.CHARGE, full)), () -> CriteriaTriggers.ITEM_USED_ON_BLOCK.trigger(hero, AT.east(), item("glowstone")));
        for (boolean lit : new boolean[] { false, true }) event("item_used_on_block", "block=beehive smoke=" + lit + " item=glass_bottle", () -> { set(1, 0, 0, Blocks.BEEHIVE.defaultBlockState().setValue(BeehiveBlock.HONEY_LEVEL, 5)); if (lit) set(1, -1, 0, Blocks.CAMPFIRE.defaultBlockState()); }, () -> CriteriaTriggers.ITEM_USED_ON_BLOCK.trigger(hero, AT.east(), item("glass_bottle")));
    }
    static void beings() throws Exception {
        for (var t : all(BuiltInRegistries.ENTITY_TYPE)) {
            if (t.value() == EntityType.PLAYER || t.value() == EntityType.FISHING_BOBBER) continue;
            String who = "who=" + name(t); Entity[] it = { null }; Ready first = () -> it[0] = AskMobs.make(t.value(), 5, 2, 0);
            event("summoned_entity", who, first, () -> CriteriaTriggers.SUMMONED_ENTITY.trigger(hero, it[0]));
            for (String i : List.of("gold_ingot", "lead", "water_bucket", "shears", "name_tag", "armadillo_scute", "wolf_armor", "golden_apple", "cookie", "stick")) event("player_interacted_with_entity", who + " item=" + i, first, () -> CriteriaTriggers.PLAYER_INTERACTED_WITH_ENTITY.trigger(hero, item(i), it[0]));
            for (String i : List.of("gold_ingot", "cookie")) { event("thrown_item_picked_up_by_entity", who + " item=" + i, first, () -> CriteriaTriggers.THROWN_ITEM_PICKED_UP_BY_ENTITY.trigger(hero, item(i), it[0])); event("thrown_item_picked_up_by_player", who + " item=" + i, first, () -> CriteriaTriggers.THROWN_ITEM_PICKED_UP_BY_PLAYER.trigger(hero, item(i), it[0])); }
            event("channeled_lightning", who, first, () -> CriteriaTriggers.CHANNELED_LIGHTNING.trigger(hero, List.of(it[0])));
            for (boolean near : new boolean[] { false, true }) event("lightning_strike", who + (near ? " far=20" : " far=2"), first, () -> { if (near) hero.setPos(AT.getX() + 22, AT.getY(), AT.getZ()); CriteriaTriggers.LIGHTNING_STRIKE.trigger(hero, (LightningBolt) AskMobs.make(EntityType.LIGHTNING_BOLT, 3, 3, 0), List.of(it[0])); });
            event("started_riding", "rides=" + name(t), first, () -> { hero.startRiding(it[0], true); });
            for (String by : List.of("spyglass", "stick")) event("using_item", who + " item=" + by + " looked-at=1", () -> { first.now(); it[0].moveTo(AT.getX() + 0.5, AT.getY(), AT.getZ() + 3.5, 0, 0); hero.lookAt(net.minecraft.commands.arguments.EntityAnchorArgument.Anchor.EYES, it[0].getBoundingBox().getCenter()); hold(item(by)); hero.startUsingItem(InteractionHand.MAIN_HAND); }, () -> CriteriaTriggers.USING_ITEM.trigger(hero, item(by)));
            if (t.value().create(level) instanceof Animal) { event("tame_animal", who, first, () -> CriteriaTriggers.TAME_ANIMAL.trigger(hero, (Animal) it[0])); event("bred_animals", who, first, () -> { AskMobs.called = new UUID(8, 1); var o = (Animal) AskMobs.make(t.value(), 6, 3, 0); AskMobs.called = null; CriteriaTriggers.BRED_ANIMALS.trigger(hero, (Animal) it[0], o, it[0] instanceof AgeableMob a ? (AgeableMob) t.value().create(level) : null); }); }
        }
        event("bred_animals", "who=horse,donkey", () -> CriteriaTriggers.BRED_ANIMALS.trigger(hero, (Animal) made(EntityType.HORSE, 2), (Animal) made(EntityType.DONKEY, 3), EntityType.MULE.create(level)));
        for (var c : all(BuiltInRegistries.CAT_VARIANT)) event("tame_animal", "who=cat coat=" + name(c), () -> { var k = (net.minecraft.world.entity.animal.Cat) made(EntityType.CAT, 2); k.setVariant(c); CriteriaTriggers.TAME_ANIMAL.trigger(hero, k); });
        for (var c : all(Vanilla.registries.registryOrThrow(Registries.WOLF_VARIANT))) event("tame_animal", "who=wolf coat=" + name(c), () -> { var k = (net.minecraft.world.entity.animal.Wolf) made(EntityType.WOLF, 2); k.setVariant(c); CriteriaTriggers.TAME_ANIMAL.trigger(hero, k); });
        event("player_interacted_with_entity", "who=wolf wears=wolf_armor item=armadillo_scute", () -> { var w = (net.minecraft.world.entity.animal.Wolf) made(EntityType.WOLF, 2); w.setBodyArmorItem(item("wolf_armor")); CriteriaTriggers.PLAYER_INTERACTED_WITH_ENTITY.trigger(hero, item("armadillo_scute"), w); });
        for (String rider : List.of("goat", "cow")) event("started_riding", "rides=boat with=" + rider, () -> { var b = AskMobs.make(EntityType.BOAT, 5, 0, 0); made(EntityType.byString(rider).orElseThrow(), 0).startRiding(b, true); hero.startRiding(b, true); }, () -> CriteriaTriggers.START_RIDING_TRIGGER.trigger(hero));
        for (int y : new int[] { 200, 318, 319 }) for (var who : List.of(EntityType.VILLAGER, EntityType.WANDERING_TRADER)) event("villager_trade", "who=" + EntityType.getKey(who).getPath() + " height=" + y, () -> hero.setPos(AT.getX() + 0.5, y, AT.getZ() + 0.5), () -> CriteriaTriggers.TRADE.trigger(hero, (AbstractVillager) made(who, 2), item("emerald")));
        event("cured_zombie_villager", "", () -> CriteriaTriggers.CURED_ZOMBIE_VILLAGER.trigger(hero, (net.minecraft.world.entity.monster.Zombie) made(EntityType.ZOMBIE_VILLAGER, 2), (Villager) made(EntityType.VILLAGER, 3)));
    }

    // ---- each by itself ----

    static void given() throws Exception {
        for (var a : Vanilla.server.getAdvancements().getAllAdvancements().stream().sorted(Comparator.comparing(h -> h.id().toString())).toList()) {
            if (!a.id().getNamespace().equals("minecraft")) continue;
            String name = a.id().getPath(); var node = Vanilla.server.getAdvancements().tree().get(a);
            var out = new TreeMap<String, String>();
            Watch.flat("", Advancement.CODEC.encodeStart(Vanilla.registries.createSerializationContext(net.minecraft.nbt.NbtOps.INSTANCE), a.value()).getOrThrow(), out);
            out.put("children", node == null ? "none" : StreamSupport.stream(node.children().spliterator(), false).map(c -> c.holder().id().getPath()).sorted().collect(Collectors.joining(",", "[", "]")));
            Scene.question("advancement/" + name, "", Watch.line(out));
            var steps = new ArrayList<>(a.value().criteria().keySet()); Collections.sort(steps);
            // All of them, one after the other: what comes when the last is reached.
            String all = Watch.thrice("given", () -> { hero(); try { undo(); AskMobs.dice(hero, 1); Watch.start(hero); int n = 0; for (String c : steps) { n++; hero.getAdvancements().award(a, c); if (hero.getAdvancements().getOrStartProgress(a).isDone()) break; } var seen = Watch.seen(hero, n); return seen; } finally { undo(); gone(); } });
            if (all != null) Scene.question("advancement/" + name, "asked=given steps=" + steps.stream().map(AskProgress::word).collect(Collectors.joining(",")).replace("%", "%25"), all);
            for (String c : steps) { hero(); undo(); boolean first = hero.getAdvancements().award(a, c), again = hero.getAdvancements().award(a, c), is = hero.getAdvancements().getOrStartProgress(a).isDone(), back = hero.getAdvancements().revoke(a, c); undo(); gone(); Scene.question("advancement-step/" + word(name + " " + c), "asked=given", "new=" + first + " again=" + again + " whole=" + is + " back=" + back); }
        }
    }

    // ---- statistics ----

    static final Set<String> counted = new HashSet<>();
    static Map<String, Integer> tally() {
        var out = new TreeMap<String, Integer>();
        @SuppressWarnings("unchecked") var all = (Map<Stat<?>, Integer>) Vanilla.get(StatsCounter.class, hero.getStats(), "stats");
        all.forEach((s, n) -> { if (n != 0) out.put(BuiltInRegistries.STAT_TYPE.getKey(s.getType()).getPath() + ":" + said(s), n); });
        return out;
    }
    static <T> String said(Stat<T> s) { return s.getValue() instanceof ResourceLocation r ? r.getPath() : s.getType().getRegistry().getKey(s.getValue()).getPath(); }
    static void count(String what, Ready first, Ready act) throws Exception {
        String got = Watch.thrice("count " + what, () -> {
            hero(); undo(); first.now(); ((Map<?, ?>) Vanilla.get(StatsCounter.class, hero.getStats(), "stats")).clear(); AskMobs.dice(hero, 1);
            try { act.now(); var out = new TreeMap<String, String>(); tally().forEach((k, n) -> out.put(k, "" + n)); return out; } finally { ((Map<?, ?>) Vanilla.get(StatsCounter.class, hero.getStats(), "stats")).clear(); undo(); gone(); }
        });
        if (got == null || got.equals("nothing")) { if (got != null && !what.startsWith("click")) System.out.println("counts for nothing: " + what); return; }
        var things = new TreeSet<String>();
        for (String w : got.split(" ")) { String k = w.split("=")[0]; if (k.startsWith("custom:")) things.add("statistic/" + k.substring(7)); things.add("statistic-kind/" + k.split(":")[0]); }
        counted.addAll(things);
        Scene.question(String.join("+", things), "act=" + what, got);
    }
    static Object call(Class<?> of, Object on, String name, Object... with) throws Exception { return AskLevel.call(of, on, name, with); }
    static void statistics() throws Exception {
        for (var id : BuiltInRegistries.CUSTOM_STAT) { var s = Stats.CUSTOM.get(id); Scene.question("statistic/" + id.getPath(), "asked=what", "criterion=" + s.getName() + " shown=" + Stream.of(0, 7, 1234, 7200, 1234567).map(n -> s.format(n).replace(' ', '_')).collect(Collectors.joining(","))); }
        for (var h : all(BuiltInRegistries.STAT_TYPE)) Scene.question("statistic-kind/" + name(h), "asked=what", "of=" + h.value().getRegistry().key().location().getPath() + " called=" + Watch.said(h.value().getDisplayName()));
        for (var b : all(BuiltInRegistries.BLOCK)) count("click block=" + name(b), () -> set(1, 0, 0, b.value().defaultBlockState()), () -> { var hit = new BlockHitResult(Vec3.atCenterOf(AT.east()), Direction.WEST, AT.east(), false); level.getBlockState(AT.east()).useWithoutItem(level, hero, hit); });
        String[][] with = { { "cauldron", "water_bucket" }, { "water_cauldron", "bucket" }, { "water_cauldron", "leather_boots" }, { "water_cauldron", "white_banner" }, { "water_cauldron", "red_shulker_box" }, { "cake", "stick" }, { "jukebox", "music_disc_cat" }, { "flower_pot", "poppy" }, { "target", "stick" }, { "note_block", "stick" } };
        for (String[] w : with) count("use block=" + w[0] + " item=" + w[1], () -> { set(1, 0, 0, BuiltInRegistries.BLOCK.get(ResourceLocation.parse(w[0])).defaultBlockState()); var i = item(w[1]); if (w[1].equals("leather_boots")) i.set(net.minecraft.core.component.DataComponents.DYED_COLOR, new net.minecraft.world.item.component.DyedItemColor(255, true)); if (w[1].equals("white_banner")) i.set(net.minecraft.core.component.DataComponents.BANNER_PATTERNS, new net.minecraft.world.level.block.entity.BannerPatternLayers.Builder().add(Vanilla.registries.registryOrThrow(Registries.BANNER_PATTERN).getHolderOrThrow(net.minecraft.world.level.block.entity.BannerPatterns.CREEPER), DyeColor.RED).build()); hold(i); }, () -> hero.gameMode.useItemOn(hero, level, hero.getMainHandItem(), InteractionHand.MAIN_HAND, new BlockHitResult(Vec3.atCenterOf(AT.east()), Direction.WEST, AT.east(), false)));
        for (String how : List.of("walk", "sprint", "crouch", "swim", "climb", "fly", "glide", "wade", "dive", "fall")) count("move how=" + how + " by=1,0,0.5", () -> {
            hero.setOnGround(List.of("walk", "sprint", "crouch").contains(how));
            switch (how) { case "sprint" -> hero.setSprinting(true); case "crouch" -> hero.setShiftKeyDown(true); case "swim" -> hero.setSwimming(true); case "glide" -> hero.startFallFlying(); case "climb" -> set(0, 0, 0, Blocks.LADDER.defaultBlockState()); case "wade" -> { set(0, 0, 0, Blocks.WATER.defaultBlockState()); call(Entity.class, hero, "updateInWaterStateAndDoFluidPushing"); } case "dive" -> { for (int y = 0; y < 3; y++) set(0, y, 0, Blocks.WATER.defaultBlockState()); call(Entity.class, hero, "updateInWaterStateAndDoFluidPushing"); call(Entity.class, hero, "updateFluidOnEyes"); } default -> {} }
        }, () -> { hero.checkMovementStatistics(1, how.equals("climb") || how.equals("fall") ? 1 : 0, 0.5); });
        for (String on : List.of("minecart", "boat", "pig", "horse", "strider")) count("ride on=" + on + " by=1,0,0.5", () -> hero.startRiding(AskMobs.make(EntityType.byString(on).orElseThrow(), 5, 0, 0), true), () -> call(ServerPlayer.class, hero, "checkRidingStatistics", 1.0, 0.0, 0.5));
        count("jump", NONE, () -> hero.jumpFromGround());
        for (String a : List.of("", "diamond_chestplate")) for (float much : new float[] { 3, 300 }) for (String how : List.of("fall", "zombie", "player")) count("hurt by=" + how + " much=" + (int) much + (a.isEmpty() ? "" : " wears=" + a), () -> { if (!a.isEmpty()) hero.setItemSlot(EquipmentSlot.CHEST, item(a)); hero.addEffect(new MobEffectInstance(MobEffects.DAMAGE_RESISTANCE, 100, 1)); hero.addEffect(new MobEffectInstance(MobEffects.ABSORPTION, 100, 0)); }, () -> hero.hurt(how.equals("fall") ? level.damageSources().fall() : how.equals("zombie") ? level.damageSources().mobAttack((LivingEntity) made(EntityType.ZOMBIE, 2)) : level.damageSources().playerAttack(hero), much));
        count("shield much=5", () -> { hero.setItemInHand(InteractionHand.OFF_HAND, item("shield")); hero.startUsingItem(InteractionHand.OFF_HAND); for (int n = 0; n < 6; n++) call(LivingEntity.class, hero, "updatingUsingItem"); }, () -> { var z = made(EntityType.ZOMBIE, 0); z.setPos(AT.getX() + 0.5, AT.getY(), AT.getZ() + 2.5); hero.hurt(level.damageSources().mobAttack((LivingEntity) z), 5); });
        for (var t : List.of(EntityType.ZOMBIE, EntityType.COW, EntityType.ARMOR_STAND)) count("kill who=" + EntityType.getKey(t).getPath(), () -> { made(t, 2); hold(item("iron_sword")); }, () -> { ((LivingEntity) AskMobs.made.getLast()).hurt(level.damageSources().playerAttack(hero), 500); });
        count("strike who=cow", () -> { made(EntityType.COW, 1); hold(item("iron_sword")); }, () -> hero.attack(AskMobs.made.getLast()));
        count("dies by=zombie", NONE, () -> hero.die(level.damageSources().mobAttack((LivingEntity) made(EntityType.ZOMBIE, 2))));
        count("mine block=stone", () -> { set(1, 0, 0, Blocks.STONE.defaultBlockState()); hold(item("iron_pickaxe")); }, () -> hero.gameMode.destroyBlock(AT.east()));
        count("break item=iron_pickaxe", () -> { var i = item("iron_pickaxe"); i.setDamageValue(i.getMaxDamage() - 1); hold(i); }, () -> hero.getMainHandItem().hurtAndBreak(1, hero, EquipmentSlot.MAINHAND));
        count("craft item=bread*3", NONE, () -> { var i = item("bread"); i.setCount(3); i.onCraftedBy(level, hero, 3); });
        count("drop item=bread*3", () -> { var i = item("bread"); i.setCount(3); hold(i); }, () -> hero.drop(true)); count("drop item=bread", () -> hold(item("bread")), () -> hero.drop(false));
        count("pick-up item=bread*3", () -> { var i = item("bread"); i.setCount(3); var e = new net.minecraft.world.entity.item.ItemEntity(level, AT.getX(), AT.getY(), AT.getZ(), i); e.setNoPickUpDelay(); level.addFreshEntity(e); AskMobs.made.add(e); }, () -> AskMobs.made.getLast().playerTouch(hero));
        for (String i : List.of("bread", "potion", "ender_pearl", "snowball", "goat_horn", "egg", "bow", "writable_book")) count("use item=" + i, () -> { hold(item(i)); hero.getFoodData().setFoodLevel(5); }, () -> { hero.gameMode.useItem(hero, level, hero.getMainHandItem(), InteractionHand.MAIN_HAND); if (hero.isUsingItem()) call(LivingEntity.class, hero, "completeUsingItem"); });
        count("tick", NONE, () -> hero.tick()); count("tick crouching=1", () -> hero.setShiftKeyDown(true), () -> hero.tick());
        count("sleep", () -> { set(1, 0, 0, Blocks.RED_BED.defaultBlockState()); level.setDayTime(18000); level.updateSkyBrightness(); }, () -> { try { hero.startSleepInBed(AT.east()); } finally { level.setDayTime(6000); level.updateSkyBrightness(); } });
        count("talk who=villager", () -> { var v = (Villager) made(EntityType.VILLAGER, 2); v.setVillagerData(new VillagerData(VillagerType.PLAINS, VillagerProfession.FARMER, 1)); }, () -> ((Villager) AskMobs.made.getLast()).mobInteract(hero, InteractionHand.MAIN_HAND));
        count("trade who=villager", () -> { var v = (Villager) made(EntityType.VILLAGER, 2); v.setVillagerData(new VillagerData(VillagerType.PLAINS, VillagerProfession.FARMER, 1)); v.setTradingPlayer(hero); }, () -> { var v = (Villager) AskMobs.made.getLast(); var m = new net.minecraft.world.inventory.MerchantMenu(1, hero.getInventory(), v); var o = v.getOffers().get(0); m.getSlot(0).set(o.getCostA().copyWithCount(64)); m.setSelectionHint(0); m.getSlot(2).onTake(hero, m.getSlot(2).getItem()); });
        count("breed who=cow", () -> { AskMobs.make(EntityType.COW, 5, 2, 0); AskMobs.called = new UUID(8, 1); AskMobs.make(EntityType.COW, 6, 3, 0); AskMobs.called = null; for (Entity e : AskMobs.made) if (e instanceof Animal a) a.setInLove(hero); }, () -> { var l = AskMobs.made.stream().filter(e -> e instanceof Animal).map(e -> (Animal) e).toList(); l.get(0).spawnChildFromBreeding(level, l.get(1)); });
        for (int n = 0; n < 3; n++) { int k = n; count("fish seed=" + n, () -> { hold(item("fishing_rod")); var f = new FishingHook(hero, level, 0, 0); f.setPos(AT.getX() + 2, AT.getY(), AT.getZ()); level.addFreshEntity(f); AskMobs.made.add(f); Vanilla.set(FishingHook.class, f, "nibble", 20); }, () -> { Watch.dice(Scene.seed(k)); hero.fishing.retrieve(hero.getMainHandItem()); }); }
        count("bell", () -> set(1, 0, 0, Blocks.BELL.defaultBlockState()), () -> ((BellBlock) Blocks.BELL).onHit(level, level.getBlockState(AT.east()), new BlockHitResult(Vec3.atCenterOf(AT.east()), Direction.NORTH, AT.east(), false), hero, true));
        count("target", () -> { set(1, 0, 0, Blocks.TARGET.defaultBlockState()); var a = (Projectile) AskMobs.make(EntityType.ARROW, 3, 0, 0); a.setOwner(hero); }, () -> level.getBlockState(AT.east()).onProjectileHit(level, level.getBlockState(AT.east()), new BlockHitResult(Vec3.atCenterOf(AT.east()).add(-0.5, 0, 0), Direction.WEST, AT.east(), false), (Projectile) AskMobs.made.getLast()));
        count("raid-omen", () -> hero.addEffect(new MobEffectInstance(MobEffects.RAID_OMEN, 100)), () -> level.getRaids().createOrExtendRaid(hero, AT));
        count("enchant", () -> { hero.giveExperienceLevels(30); }, () -> hero.onEnchantmentPerformed(item("book"), 1)); count("leave", NONE, () -> { hero.awardStat(Stats.LEAVE_GAME); });
        var never = new TreeSet<String>(); for (var id : BuiltInRegistries.CUSTOM_STAT) if (!counted.contains("statistic/" + id.getPath())) never.add(id.getPath());
        System.out.println("never counted: " + never);
    }

    public static void main(String[] args) throws Exception {
        Vanilla.boot(Path.of(System.getProperty("java.io.tmpdir"), "world"));
        level = AskMobs.level = AskItems.level = AskSpawns.level = AskHolders.level = AskLevel.level = Scene.level; AT = Scene.MID;
        AskCommands.level = level; AskCommands.server = Vanilla.server; AskCommands.ready();
        Scene.open("progress", args[0]);
        Scene.flat(6, 6); Scene.lights = false;
        new Scene().fill(-6, -2, -6, 6, -1, 6, Blocks.STONE.defaultBlockState()).lay();
        String part = System.getProperty("only", "");
        var quiet = org.apache.logging.log4j.Level.OFF; org.apache.logging.log4j.core.config.Configurator.setRootLevel(quiet);
        long from = System.nanoTime();
        var report = new ArrayList<String>();
        if (part.isEmpty() || part.equals("stats")) { statistics(); report.add("statistics " + (System.nanoTime() - from) / 1_000_000_000); }
        if (part.isEmpty() || part.equals("given")) { given(); report.add("given " + (System.nanoTime() - from) / 1_000_000_000); }
        if (part.isEmpty() || part.equals("events")) { events(); report.add("events " + (System.nanoTime() - from) / 1_000_000_000); }
        org.apache.logging.log4j.core.config.Configurator.setRootLevel(org.apache.logging.log4j.Level.INFO);
        System.out.println(report);
        var all = new TreeSet<String>(); for (var a : Vanilla.server.getAdvancements().getAllAdvancements()) if (a.id().getNamespace().equals("minecraft")) for (String c : a.value().criteria().keySet()) if (!had.contains(a.id().getPath() + " " + c)) all.add(a.id().getPath() + " " + c);
        System.out.println(all.size() + " steps nothing here was: " + all.stream().limit(80).toList());
        Watch.refused.forEach((k, n) -> System.out.println("vanilla cannot: " + n + "x " + k));
        Scene.close("progress");
        Runtime.getRuntime().halt(0);
    }
}
