import com.google.gson.*;
import com.mojang.brigadier.tree.CommandNode;
import java.nio.file.*;
import java.util.*;
import java.util.zip.GZIPOutputStream;
import net.minecraft.commands.CommandSourceStack;
import net.minecraft.core.*;
import net.minecraft.core.registries.*;
import net.minecraft.network.protocol.PacketFlow;
import net.minecraft.network.protocol.configuration.ConfigurationProtocols;
import net.minecraft.network.protocol.game.GameProtocols;
import net.minecraft.network.protocol.handshake.HandshakeProtocols;
import net.minecraft.network.protocol.login.LoginProtocols;
import net.minecraft.network.protocol.status.StatusProtocols;
import net.minecraft.world.effect.*;
import net.minecraft.world.entity.*;
import net.minecraft.world.entity.ai.attributes.DefaultAttributes;
import net.minecraft.world.entity.ai.goal.*;
import net.minecraft.world.item.*;
import net.minecraft.world.item.crafting.RecipeHolder;
import net.minecraft.world.level.GameRules;
import net.minecraft.world.level.biome.MobSpawnSettings;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.entity.BlockEntityType;
import net.minecraft.world.level.block.state.BlockBehaviour;

/** Everything the 1.21.1 server has, one line each: `<kind> TAB <thing> TAB <the vanilla code or data that decides it>`. */
public class AskList {
    static final TreeSet<String> lines = new TreeSet<>();
    static void add(String kind, String thing, String where) { lines.add(kind + "\t" + thing + "\t" + where); }
    static String path(Class<?> c) { return c.getName().replace('.', '/'); }

    /** What a block can do beyond standing there. */
    static final String[] BLOCK = { "randomTick", "tick", "neighborChanged", "updateShape", "canSurvive", "onPlace", "onRemove", "useWithoutItem", "useItemOn",
        "attack", "entityInside", "stepOn", "fallOn", "updateEntityAfterFallOn", "onProjectileHit", "getSignal", "getDirectSignal", "getAnalogOutputSignal", "setPlacedBy",
        "getStateForPlacement", "performBonemeal", "handlePrecipitation", "wasExploded", "spawnAfterBreak", "triggerEvent", "playerWillDestroy", "playerDestroy",
        "canBeReplaced", "onLand", "onBrokenAfterFall", "onExplosionHit", "getDestroyProgress", "rotate", "mirror", "getMenuProvider", "getCloneItemStack", "pickupBlock", "placeLiquid", "getDrops" };
    static final String[] ITEM = { "use", "useOn", "interactLivingEntity", "finishUsingItem", "releaseUsing", "onUseTick", "inventoryTick", "hurtEnemy", "postHurtEnemy", "mineBlock",
        "getUseDuration", "getAttackDamageBonus", "canAttackBlock", "overrideStackedOnOther", "overrideOtherStackedOnMe", "onCraftedBy", "onCraftedPostProcess", "onDestroyed", "getDestroySpeed", "isCorrectToolForDrops", "asProjectile", "place", "updateCustomBlockEntityTag" };
    static final String[] ENTITY = { "tick", "baseTick", "aiStep", "customServerAiStep", "hurt", "die", "dropCustomDeathLoot", "dropAllDeathLoot", "doHurtTarget", "mobInteract", "interact", "interactAt",
        "finalizeSpawn", "populateDefaultEquipmentSlots", "checkFallDamage", "causeFallDamage", "thunderHit", "playerTouch", "performRangedAttack", "canBeAffected", "travel", "getBreedOffspring", "isFood", "removeWhenFarAway", "isInvulnerableTo",
        "onHitEntity", "onHitBlock", "onHit", "push", "remove", "rideTick", "positionRider", "convertTo", "actuallyHurt", "getAmbientSound", "getHurtSound", "getDeathSound", "addAdditionalSaveData", "readAdditionalSaveData", "handleEntityEvent", "igniteForSeconds", "getExperienceReward", "getBaseExperienceReward" };
    static final String[] EFFECT = { "applyEffectTick", "applyInstantenousEffect", "shouldApplyEffectTickThisTick", "onEffectStarted", "onEffectAdded", "onMobRemoved", "onMobHurt" };

    static void walk(CommandNode<CommandSourceStack> node, String so_far, Set<CommandNode<?>> above) {
        for (var child : node.getChildren()) {
            String at = so_far + (so_far.isEmpty() ? "" : " ") + (child instanceof com.mojang.brigadier.tree.LiteralCommandNode ? child.getName() : "<" + child.getName() + ">");
            if (child.getCommand() != null) add("command", at, "data");
            if (child.getRedirect() != null) add("command", at + " ...", "redirect");
            else if (above.add(child)) { walk(child, at, above); above.remove(child); }
        }
    }

    static void packets(String phase, net.minecraft.network.ProtocolInfo.Unbound<?, ?> p) {
        p.listPackets((type, id) -> add("packet", phase + "/" + (type.flow() == PacketFlow.CLIENTBOUND ? "to-client" : "to-server") + "/" + type.id().getPath() + " " + id, "net/minecraft/network/protocol"));
    }

    static void goals(String who, String list, GoalSelector of) {
        for (WrappedGoal g : of.getAvailableGoals()) {
            Class<?> c = g.getGoal().getClass();
            add("goal", who + " " + list + " " + g.getPriority() + " " + c.getName().replaceAll(".*\\.", ""), path(c));
        }
    }

    static String plain(String printed) { return printed.replaceAll("\\$\\$Lambda/0x[0-9a-f]+(@[0-9a-f]+)?", "").replaceAll("@[0-9a-f]{5,8}\\b", ""); }
    static final Set<String> behaviors = new HashSet<>();
    /** A behaviour made in place prints where in memory it lies, which is another place every time: that is left off, and those then
     *  alike are numbered. */
    static void behavior(String printed, String where) {
        String said = plain(printed), name = said;
        for (int n = 2; !behaviors.add(name); n++) name = said + " (" + n + ")";
        add("goal", name, where);
    }

    static <T> void registry(String kind, net.minecraft.resources.ResourceKey<? extends net.minecraft.core.Registry<T>> of) { for (var h : Vanilla.registries.registryOrThrow(of).holders().toList()) add(kind, h.key().location().getPath(), "data"); }

    /** What the world is made by: every biome and what it is strewn with in each step, every feature, carver, structure and piece of one, and the noise beneath. */
    static void generation() {
        registry("biome", Registries.BIOME); registry("feature", Registries.CONFIGURED_FEATURE); registry("placed-feature", Registries.PLACED_FEATURE); registry("carver", Registries.CONFIGURED_CARVER);
        registry("structure", Registries.STRUCTURE); registry("structure-set", Registries.STRUCTURE_SET); registry("structure-pool", Registries.TEMPLATE_POOL); registry("structure-weathering", Registries.PROCESSOR_LIST);
        registry("noise", Registries.NOISE); registry("density", Registries.DENSITY_FUNCTION); registry("terrain", Registries.NOISE_SETTINGS); registry("dimension-type", Registries.DIMENSION_TYPE);
        registry("world-preset", Registries.WORLD_PRESET); registry("flat-preset", Registries.FLAT_LEVEL_GENERATOR_PRESET); registry("biome-layout", Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST);
        for (var b : Vanilla.registries.registryOrThrow(Registries.BIOME).holders().toList()) {
            var steps = b.value().getGenerationSettings().features();
            for (int n = 0; n < steps.size(); n++) if (steps.get(n).size() > 0) add("biome-decoration", b.key().location().getPath() + " " + net.minecraft.world.level.levelgen.GenerationStep.Decoration.values()[n].getName(), "data");
        }
        // Only the game's own: its test server brings none, and a pack switched off is not on it.
        Vanilla.server.getStructureManager().listTemplates().filter(t -> t.getNamespace().equals("minecraft")).forEach(t -> add("structure-piece", t.getPath(), "data"));
    }

    /** Every offer a villager of a trade can make at a level, by its place among them, and what villagers think of a player by. */
    static void trades() {
        var by = net.minecraft.world.entity.npc.VillagerTrades.TRADES;
        by.forEach((who, levels) -> levels.int2ObjectEntrySet().forEach(l -> offers(who.name() + " " + l.getIntKey(), l.getValue())));
        net.minecraft.world.entity.npc.VillagerTrades.WANDERING_TRADER_TRADES.int2ObjectEntrySet().forEach(l -> offers("wandering_trader " + l.getIntKey(), l.getValue()));
        for (var g : net.minecraft.world.entity.ai.gossip.GossipType.values()) add("gossip", g.getSerializedName(), "net/minecraft/world/entity/ai/gossip/GossipType");
        for (String m : List.of("getPlayerReputation", "onReputationEventFrom", "updateSpecialPrices", "rewardTradeXp", "increaseMerchantCareer", "shouldRestock", "restock", "eatAndDigestFood", "canBreed", "gossip", "spawnGolemIfNeeded", "wantsToPickUp", "setLastHurtByMob")) add("villager", m, "net/minecraft/world/entity/npc/Villager." + m);
    }
    static void offers(String of, net.minecraft.world.entity.npc.VillagerTrades.ItemListing[] all) { for (int n = 0; n < all.length; n++) add("trade", of + " " + n + " " + all[n].getClass().getSimpleName(), path(all[n].getClass())); }

    /** Who comes in each wave, and what else a raid does. */
    static void raids() throws Exception {
        Class<?> type = Class.forName("net.minecraft.world.entity.raid.Raid$RaiderType");
        for (Object t : (Object[]) Vanilla.get(type, null, "VALUES")) {
            int[] waves = (int[]) Vanilla.get(type, t, "spawnsPerWaveBeforeBonus");
            for (int n = 1; n < waves.length; n++) add("raid-wave", t.toString().toLowerCase(Locale.ROOT) + " " + n, "net/minecraft/world/entity/raid/Raid.getDefaultNumSpawns");
            add("raid-bonus", t.toString().toLowerCase(Locale.ROOT), "net/minecraft/world/entity/raid/Raid.getPotentialBonusSpawns");
        }
        for (String m : List.of("getNumGroups", "getEnchantOdds", "tick", "absorbRaidOmen", "findRandomSpawnPos", "moveRaidCenterToNearbyVillageSection", "spawnGroup", "joinRaid", "updateRaiders", "updateBossbar", "removeFromRaid", "addHeroOfTheVillage", "stop", "save")) add("raid", m, "net/minecraft/world/entity/raid/Raid." + m);
        for (String m : List.of("createOrExtendRaid", "getNearbyRaid", "canJoinRaid", "tick")) add("raid", "Raids." + m, "net/minecraft/world/entity/raid/Raids." + m);
    }

    /** What a player is told they have done: advancements and each thing that counts towards one, statistics, and scoreboards. */
    static void progress() {
        for (var a : Vanilla.server.getAdvancements().getAllAdvancements()) {
            if (!a.id().getNamespace().equals("minecraft")) continue;
            add("advancement", a.id().getPath(), "data");
            a.value().criteria().forEach((name, c) -> add("advancement-step", a.id().getPath() + " " + name, "data " + BuiltInRegistries.TRIGGER_TYPES.getKey(c.trigger()).getPath()));
        }
        BuiltInRegistries.TRIGGER_TYPES.forEach(t -> add("advancement-trigger", BuiltInRegistries.TRIGGER_TYPES.getKey(t).getPath(), path(t.getClass())));
        BuiltInRegistries.STAT_TYPE.forEach(t -> add("statistic-kind", BuiltInRegistries.STAT_TYPE.getKey(t).getPath(), "net/minecraft/stats/Stats"));
        BuiltInRegistries.CUSTOM_STAT.forEach(t -> add("statistic", t.getPath(), "net/minecraft/stats/Stats"));
        for (String c : net.minecraft.world.scores.criteria.ObjectiveCriteria.getCustomCriteriaNames()) add("scoreboard-criterion", c, "net/minecraft/world/scores/criteria/ObjectiveCriteria");
        for (var d : net.minecraft.world.scores.DisplaySlot.values()) add("scoreboard-place", d.getSerializedName(), "net/minecraft/world/scores/DisplaySlot");
        for (var v : net.minecraft.world.scores.Team.Visibility.values()) add("team-rule", "visibility " + v.name, "net/minecraft/world/scores/Team");
        for (var v : net.minecraft.world.scores.Team.CollisionRule.values()) add("team-rule", "collision " + v.name, "net/minecraft/world/scores/Team");
        BuiltInRegistries.NUMBER_FORMAT_TYPE.keySet().forEach(k -> add("scoreboard-number", k.getPath(), "net/minecraft/network/chat/numbers"));
        for (String m : List.of("addObjective", "removeObjective", "setDisplayObjective", "resetSinglePlayerScore", "resetAllPlayerScores", "addPlayerTeam", "removePlayerTeam", "addPlayerToTeam", "removePlayerFromTeam", "forAllObjectives", "entityRemoved", "savePlayerScores", "loadPlayerScores")) add("scoreboard", m, "net/minecraft/world/scores/Scoreboard." + m);
    }

    /** Each way of clicking in each kind of window. */
    static void menus() {
        BuiltInRegistries.MENU.forEach(m -> { for (var c : net.minecraft.world.inventory.ClickType.values()) add("menu-click", BuiltInRegistries.MENU.getKey(m).getPath() + "/" + c.name().toLowerCase(Locale.ROOT), "net/minecraft/world/inventory/AbstractContainerMenu.doClick"); });
    }

    public static void main(String[] args) throws Exception {
        Vanilla.boot(Files.createTempDirectory(Path.of(System.getProperty("java.io.tmpdir")), "world"));
        var level = Vanilla.level;
        for (Block b : BuiltInRegistries.BLOCK) {
            String name = BuiltInRegistries.BLOCK.getKey(b).getPath();
            add("block", name, path(b.getClass()));
            for (String m : BLOCK) {
                Class<?> own = Vanilla.owner(b.getClass(), Block.class, m);
                // One that vanilla never calls for any state of the block is not something the block does.
                if (m.equals("randomTick") && b.getStateDefinition().getPossibleStates().stream().noneMatch(BlockBehaviour.BlockStateBase::isRandomlyTicking)) continue;
                if (own != null) add("block-" + m, name, path(own) + "." + m);
            }
        }
        for (Item i : BuiltInRegistries.ITEM) {
            String name = BuiltInRegistries.ITEM.getKey(i).getPath();
            add("item", name, path(i.getClass()));
            for (String m : ITEM) {
                Class<?> own = Vanilla.owner(i.getClass(), Item.class, m);
                if (own != null) add("item-" + m, name, path(own) + "." + m);
            }
        }
        for (EntityType<?> t : BuiltInRegistries.ENTITY_TYPE) {
            String name = BuiltInRegistries.ENTITY_TYPE.getKey(t).getPath();
            Entity e = t == EntityType.PLAYER ? null : t.create(level);
            Class<?> c = e == null ? net.minecraft.server.level.ServerPlayer.class : e.getClass();
            add("entity", name, path(c));
            for (String m : ENTITY) {
                Class<?> own = Vanilla.owner(c, Entity.class, m);
                if (own != null) add("entity-" + m, name, path(own) + "." + m);
            }
            if (e instanceof Mob mob) {
                goals(name, "does", (GoalSelector) Vanilla.get(Mob.class, mob, "goalSelector"));
                goals(name, "targets", (GoalSelector) Vanilla.get(Mob.class, mob, "targetSelector"));
                var brain = mob.getBrain();
                @SuppressWarnings("unchecked") var byPriority = (Map<Integer, Map<?, Set<?>>>) Vanilla.get(net.minecraft.world.entity.ai.Brain.class, brain, "availableBehaviorsByPriority");
                byPriority.forEach((priority, m) -> m.forEach((activity, set) -> set.forEach(b -> behavior(name + " brain " + priority + " " + activity + " " + ((net.minecraft.world.entity.ai.behavior.BehaviorControl<?>) b).debugString(), path(b.getClass())))));
            }
            if (e instanceof LivingEntity l && DefaultAttributes.hasSupplier(t)) {
                @SuppressWarnings("unchecked") var type = (EntityType<? extends LivingEntity>) t;
                for (var a : BuiltInRegistries.ATTRIBUTE.holders().toList())
                    if (DefaultAttributes.getSupplier(type).hasAttribute(a)) add("attribute", name + " " + a.key().location().getPath(), "data");
            }
        }
        BuiltInRegistries.BLOCK_ENTITY_TYPE.keySet().forEach(k -> {
            BlockEntityType<?> t = BuiltInRegistries.BLOCK_ENTITY_TYPE.get(k);
            for (Block b : BuiltInRegistries.BLOCK) {
                if (!t.isValid(b.defaultBlockState())) continue;
                var ticker = ((EntityBlock) b).getTicker(level, b.defaultBlockState(), t);
                add(ticker == null ? "block-entity" : "block-entity-tick", k.getPath() + " " + BuiltInRegistries.BLOCK.getKey(b).getPath(), path(t.create(BlockPos.ZERO, b.defaultBlockState()).getClass()));
            }
        });
        for (MobEffect e : BuiltInRegistries.MOB_EFFECT) {
            String name = BuiltInRegistries.MOB_EFFECT.getKey(e).getPath();
            add("effect", name, path(e.getClass()));
            for (String m : EFFECT) {
                Class<?> own = Vanilla.owner(e.getClass(), MobEffect.class, m);
                if (own != null) add("effect-" + m, name, path(own) + "." + m);
            }
            e.createModifiers(0, (a, m) -> add("effect-attribute", name + " " + a.unwrapKey().get().location().getPath(), "data"));
        }
        for (var e : Vanilla.registries.registryOrThrow(Registries.ENCHANTMENT).holders().toList()) {
            add("enchantment", e.key().location().getPath(), "data");
            for (var c : e.value().effects()) add("enchantment-effect", e.key().location().getPath() + " " + BuiltInRegistries.ENCHANTMENT_EFFECT_COMPONENT_TYPE.getKey(c.type()).getPath(), "data");
        }
        for (RecipeHolder<?> r : Vanilla.server.getRecipeManager().getRecipes())
            add("recipe", r.id().getPath(), "data " + BuiltInRegistries.RECIPE_TYPE.getKey(r.value().getType()).getPath() + " " + BuiltInRegistries.RECIPE_SERIALIZER.getKey(r.value().getSerializer()).getPath());
        for (var k : Vanilla.server.reloadableRegistries().getKeys(Registries.LOOT_TABLE)) add("loot-table", k.getPath(), "data");
        walk(Vanilla.server.getCommands().getDispatcher().getRoot(), "", Collections.newSetFromMap(new IdentityHashMap<>()));
        GameRules.visitGameRuleTypes(new GameRules.GameRuleTypeVisitor() {
            @Override public <T extends GameRules.Value<T>> void visit(GameRules.Key<T> key, GameRules.Type<T> type) { add("game-rule", key.getId(), "net/minecraft/world/level/GameRules"); }
        });
        packets("handshake", HandshakeProtocols.SERVERBOUND_TEMPLATE);
        packets("status", StatusProtocols.SERVERBOUND_TEMPLATE); packets("status", StatusProtocols.CLIENTBOUND_TEMPLATE);
        packets("login", LoginProtocols.SERVERBOUND_TEMPLATE); packets("login", LoginProtocols.CLIENTBOUND_TEMPLATE);
        packets("configuration", ConfigurationProtocols.SERVERBOUND_TEMPLATE); packets("configuration", ConfigurationProtocols.CLIENTBOUND_TEMPLATE);
        packets("play", GameProtocols.SERVERBOUND_TEMPLATE); packets("play", GameProtocols.CLIENTBOUND_TEMPLATE);
        for (var b : Vanilla.registries.registryOrThrow(Registries.BIOME).holders().toList())
            for (MobCategory c : MobCategory.values())
                for (MobSpawnSettings.SpawnerData s : b.value().getMobSettings().getMobs(c).unwrap())
                    add("spawn", b.key().location().getPath() + " " + c.getName() + " " + BuiltInRegistries.ENTITY_TYPE.getKey(s.type).getPath() + " " + s.getWeight() + " " + s.minCount + "-" + s.maxCount, "data");
        var brewing = Vanilla.server.potionBrewing();
        for (var p : BuiltInRegistries.POTION.holders().toList())
            for (Item i : BuiltInRegistries.ITEM) {
                ItemStack bottle = net.minecraft.world.item.alchemy.PotionContents.createItemStack(Items.POTION, p), with = new ItemStack(i);
                if (brewing.hasPotionMix(bottle, with)) add("brewing", p.key().location().getPath() + " + " + BuiltInRegistries.ITEM.getKey(i).getPath(), "net/minecraft/world/item/alchemy/PotionBrewing.mix");
            }
        // What the level itself does each tick, whoever stands in it.
        for (String m : List.of("tickTime", "tickCustomSpawners", "tickChunk", "tickPrecipitation", "tickFluid", "tickBlock", "advanceWeatherCycle", "runBlockEvents", "updateSkyBrightness", "announceSleepStatus", "wakeUpAllPlayers", "findLightningTargetAround"))
            add("level-tick", m, "net/minecraft/server/level/ServerLevel." + m);
        for (Object s : (List<?>) Vanilla.get(net.minecraft.server.level.ServerLevel.class, Vanilla.server.overworld(), "customSpawners")) add("level-tick", s.getClass().getSimpleName(), path(s.getClass()) + ".tick");

        generation(); trades(); raids(); menus(); progress();

        Path out = Path.of(args[0], "list.tsv.gz");
        try (var w = new GZIPOutputStream(Files.newOutputStream(out))) { w.write((String.join("\n", lines) + "\n").getBytes("UTF-8")); }
        var count = new TreeMap<String, Integer>();
        for (String l : lines) count.merge(l.substring(0, l.indexOf('\t')), 1, Integer::sum);
        System.out.println(lines.size() + " things: " + count);
        Runtime.getRuntime().halt(0);
    }
}
