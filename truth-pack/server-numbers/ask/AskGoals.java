import java.lang.reflect.*;
import java.nio.file.Path;
import java.util.*;
import java.util.regex.*;
import java.util.stream.*;
import net.minecraft.core.*;
import net.minecraft.core.registries.*;
import net.minecraft.server.level.*;
import net.minecraft.tags.PoiTypeTags;
import net.minecraft.util.Unit;
import net.minecraft.world.Difficulty;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.entity.*;
import net.minecraft.world.entity.ai.*;
import net.minecraft.world.entity.ai.behavior.*;
import net.minecraft.world.entity.ai.goal.*;
import net.minecraft.world.entity.ai.memory.*;
import net.minecraft.world.entity.ai.village.poi.PoiManager;
import net.minecraft.world.entity.animal.*;
import net.minecraft.world.entity.animal.horse.AbstractHorse;
import net.minecraft.world.entity.item.ItemEntity;
import net.minecraft.world.entity.monster.*;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.entity.raid.*;
import net.minecraft.world.entity.schedule.Activity;
import net.minecraft.world.item.*;
import net.minecraft.world.level.GameRules;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.*;
import net.minecraft.world.phys.*;

/** What each thing a mob has in mind makes it do. The mob keeps that one goal, or that one behaviour of its brain, and nothing else to think of; it stands in
 *  a yard with what mobs look for in it, somebody may be near, something may have been done to it, and it lives two seconds.
 *  `Q goal/<name> seed=<n> with=<who@x,z[:held]+…> is=<what is so,…> ticks=<n> memory=<what it remembers,…> tell=<memories>`: `ran` is in which of the 40 ticks, or as
 *  many as are told, it was at it. First everybody is asked in the same ways; then each in the ways that wake it alone (`wakers`), and with other dice. */
final class AskGoals {
    static ServerLevel level;
    static final int TICKS = 40;
    static final long NOW = 24000L * 10;

    /** What is so in one try. */
    record Sit(String with, Set<String> is, int ticks) {
        static Sit of(String with, String... is) { return new Sit(with, new LinkedHashSet<>(List.of(is)), TICKS); }
        Sit lives(int ticks) { return new Sit(with, is, ticks); }
        String told() { return (with.isEmpty() ? "" : " with=" + with) + (is.isEmpty() ? "" : " is=" + String.join(",", is)) + (ticks == TICKS ? "" : " ticks=" + ticks); }
    }

    static Scene yard() {
        var s = new Scene().fill(-12, -2, -12, 12, -2, 12, Blocks.STONE.defaultBlockState()).fill(-12, -1, -12, 12, -1, 12, Blocks.GRASS_BLOCK.defaultBlockState());
        s.fill(-10, -1, -10, -6, -1, -6, Blocks.WATER.defaultBlockState()).fill(-5, -1, -10, -5, -1, -6, Blocks.SAND.defaultBlockState()).put(-5, 0, -8, Blocks.TURTLE_EGG.defaultBlockState());
        s.fill(9, -1, -11, 10, -1, -10, Blocks.LAVA.defaultBlockState());
        s.put(1, 0, 1, Blocks.SHORT_GRASS.defaultBlockState()).put(2, 0, -3, Blocks.POPPY.defaultBlockState()).put(3, 0, -3, Blocks.DANDELION.defaultBlockState()).put(-1, 0, 0, Blocks.STONE.defaultBlockState());
        s.put(-3, 0, 5, Blocks.BEE_NEST.defaultBlockState()).put(-4, 0, 3, Blocks.SWEET_BERRY_BUSH.defaultBlockState().setValue(SweetBerryBushBlock.AGE, 3));
        s.fill(5, -1, 5, 6, -1, 6, Blocks.FARMLAND.defaultBlockState()).fill(5, 0, 5, 5, 0, 6, Blocks.CARROTS.defaultBlockState().setValue(CropBlock.AGE, 7)).fill(6, 0, 5, 6, 0, 6, Blocks.WHEAT.defaultBlockState().setValue(CropBlock.AGE, 3));
        var bed = Blocks.WHITE_BED.defaultBlockState().setValue(BedBlock.FACING, Direction.SOUTH);
        s.put(4, 0, -5, bed).put(4, 0, -4, bed.setValue(BedBlock.PART, BedPart.HEAD));
        s.put(6, 0, -2, Blocks.CHEST.defaultBlockState()).put(7, 0, -2, Blocks.FURNACE.defaultBlockState().setValue(AbstractFurnaceBlock.LIT, true));
        s.fill(7, 3, -6, 11, 3, 0, Blocks.STONE.defaultBlockState());
        var door = Blocks.OAK_DOOR.defaultBlockState();
        s.put(-8, 0, 2, door).put(-8, 1, 2, door.setValue(DoorBlock.HALF, DoubleBlockHalf.UPPER));
        return s.put(3, 0, 8, Blocks.POWDER_SNOW.defaultBlockState()).put(-6, 0, 4, Blocks.BELL.defaultBlockState()).put(-6, 0, 6, Blocks.COMPOSTER.defaultBlockState()).put(-6, 0, 8, Blocks.LECTERN.defaultBlockState());
    }

    // ---- what may be so ----

    static List<Sit> sits(EntityType<?> t, String goal) {
        var out = new ArrayList<Sit>();
        String own = name(t), eats = food(t);
        out.add(Sit.of("")); out.add(Sit.of("", "night"));
        for (String w : List.of("player@0,3", "zombie@0,3")) { out.add(Sit.of(w)); out.add(Sit.of(w, "target")); out.add(Sit.of(w, "hurt")); }
        out.add(Sit.of("player@0,7", "target")); out.add(Sit.of("player@0,1", "target")); out.add(Sit.of("villager@0,3", "target"));
        out.add(Sit.of("", "fire")); out.add(Sit.of("", "air")); out.add(Sit.of("", "snowed"));
        if (eats != null) { out.add(Sit.of("player@0,5:" + eats)); out.add(Sit.of(own + "@2,1", "love")); out.add(Sit.of(own + "@6,1", "young")); }
        out.add(Sit.of("player@0,11", "tame")); out.add(Sit.of("player@0,4", "tame", "sit")); out.add(Sit.of("player@0,4+zombie@3,3", "tame", "owner-hits")); out.add(Sit.of("player@0,4+zombie@3,3", "tame", "owner-hit"));
        out.add(Sit.of("player@0,4", "tame", "owner-sleeps", "night")); out.add(Sit.of("player@0,0", "ridden")); out.add(Sit.of("player@0,4", "tame")); out.add(Sit.of("player@0,2", "stared")); out.add(Sit.of("player@0,2", "trades"));
        out.add(Sit.of("", "own")); out.add(Sit.of("", "own", "night")); out.add(Sit.of("player@0,5", "own", "target")); out.add(Sit.of("player@0,2", "own", "target")); out.add(Sit.of("zombie@0,3", "own", "hurt"));
        if (goal.contains("Tempt")) out.add(0, Sit.of("player@0,5:golden_apple"));
        if (goal.contains("LookedAt") || goal.contains("LookForPlayer")) out.add(0, Sit.of("player@0,5", "target", "stared"));
        if (goal.contains("AttackPlayers")) out.add(0, Sit.of("polar_bear@2,2+player@0,5", "others-young"));
        if (goal.contains("Defense") || goal.contains("DefendWandering")) out.add(0, Sit.of("wandering_trader@2,2+zombie@0,5", "leashed"));
        if (goal.contains("Hero")) out.add(0, Sit.of("player@0,3", "hero"));
        if (own.equals("villager")) { out.add(Sit.of("", "asleep")); out.add(Sit.of("", "asleep", "night")); out.add(Sit.of("", "novice")); out.add(Sit.of("", "by-job")); out.add(Sit.of("", "by-bed", "night")); for (String k : List.of("raided", "raided-won")) { out.add(Sit.of("", k)); out.add(Sit.of("player@0,5", k)); } }
        if (goal.contains("Door")) out.add(Sit.of("", "by-door"));
        if (goal.contains("Admiring") || goal.contains("attack_target")) for (String k : List.of("hoglin", "piglin", "slime", "magma_cube", "drowned", "tropical_fish", "warden", "zombified_piglin")) out.add(Sit.of(k + "@0,2", "target"));
        if (goal.contains("StartAttacking") || goal.contains("Tongue") || goal.contains("Roar")) for (String k : List.of("slime", "magma_cube", "drowned", "tropical_fish", "player", "hoglin")) out.add(Sit.of(k + "@0,2"));
        if (goal.contains("Admiring")) out.add(Sit.of("", "offhand-gold"));
        if (goal.contains("Raid") || goal.contains("Hold") || goal.contains("Door") || goal.contains("Banner") || goal.contains("Healable")) for (String k : List.of("raid", "raid-won", "raid-banner")) { out.add(Sit.of("", k)); out.add(Sit.of("player@0,5", k, "target")); out.add(Sit.of("vindicator@0,3", k)); }
        if (goal.contains("Patrol") || goal.contains("Flock") || goal.contains("Caravan")) { out.add(Sit.of(own + "@2,2+" + own + "@3,2", "patrol")); out.add(Sit.of(own + "@2,2+" + own + "@3,2", "leashed")); }
        for (String k : List.of("villager", "iron_golem", "wolf", "cat", "ocelot", "sheep", "chicken", "rabbit", "turtle", "skeleton", "creeper", "piglin", "wither_skeleton", "zombified_piglin", "hoglin", "snow_golem", "endermite", "axolotl", "cod", "squid", "polar_bear", "fox", "llama", "wandering_trader", "pillager", "panda", "parrot", "armadillo", "witch", "boat", own)) out.add(Sit.of(k + "@0,4"));
        for (String k : List.of("villager", "turtle", "hoglin", "wandering_trader")) out.add(Sit.of(k + "@0,4", "others-young"));
        for (String k : List.of("item:sweet_berries", "item:gold_ingot", "item:cod", "item:bread", "item:bamboo", "item:crossbow", "item:slime_ball", "item:apple")) out.add(Sit.of("item@0,3:" + k.substring(5)));
        out.add(Sit.of("player@0,4:diamond_sword", "own", "hurt")); out.add(Sit.of("", "rain")); out.add(Sit.of("player@0,8:porkchop", "tame"));
        return out;
    }
    static String name(EntityType<?> t) { return EntityType.getKey(t).getPath(); }
    static final Map<EntityType<?>, Optional<String>> foods = new HashMap<>();
    static String food(EntityType<?> t) {
        return foods.computeIfAbsent(t, k -> {
            Entity e = k.create(level);
            String f = !(e instanceof Animal a) ? null : BuiltInRegistries.ITEM.stream().filter(i -> i != Items.AIR && a.isFood(new ItemStack(i))).findFirst().map(i -> BuiltInRegistries.ITEM.getKey(i).getPath()).orElse("wheat");
            return Optional.ofNullable(e instanceof Animal ? f : null);
        }).orElse(null);
    }

    static final List<Entity> others = new ArrayList<>();
    static LivingEntity other(int n) { return others.size() > n && others.get(n) instanceof LivingEntity l ? l : null; }
    static ServerPlayer player() { return (ServerPlayer) others.stream().filter(o -> o instanceof ServerPlayer).findFirst().orElse(null); }

    static void set(Class<?> c, Object o, String f, Object v) { Vanilla.set(c, o, f, v); }
    static BlockPos at(int x, int y, int z) { return Scene.MID.offset(x, y, z); }

    static void apply(Mob e, Sit sit) throws Exception {
        others.clear();
        boolean young = sit.is.contains("others-young");
        for (String one : sit.with.isEmpty() ? new String[0] : sit.with.split("\\+")) {
            String[] p = one.split("[@,:]");
            AskMobs.called = new UUID(9, others.size());
            Entity o = AskMobs.helper(EntityType.byString(p[0]).orElseThrow(), Double.parseDouble(p[1]), Double.parseDouble(p[2]));
            AskMobs.called = null;
            if (p.length > 3) { if (o instanceof ItemEntity i) { i.setItem(AskLoot.item(p[3])); i.setNoPickUpDelay(); i.setDeltaMovement(Vec3.ZERO); } else ((LivingEntity) o).setItemInHand(InteractionHand.MAIN_HAND, AskLoot.item(p[3])); }
            o.setYRot(180); o.setYHeadRot(180); o.setYBodyRot(180);
            if (young && o instanceof AgeableMob a) a.setBaby(true);
            others.add(o);
        }
        e.tickCount = 200; e.setOnGround(true);
        if (e instanceof Bee) for (String wait : List.of("remainingCooldownBeforeLocatingNewFlower", "remainingCooldownBeforeLocatingNewHive")) set(Bee.class, e, wait, 0);
        var data = level.getServer().getWorldData().overworldData();
        level.setRainLevel(sit.is.contains("rain") ? 1 : 0); data.setRaining(sit.is.contains("rain"));
        LivingEntity first = other(0);
        for (String is : sit.is) switch (is) {
            case "target" -> { e.setTarget(first); if (knows(e, MemoryModuleType.ATTACK_TARGET)) e.getBrain().setMemory(MemoryModuleType.ATTACK_TARGET, first); }
            case "hurt" -> { if (first instanceof Player p) e.hurt(level.damageSources().playerAttack(p), 1); else e.hurt(level.damageSources().mobAttack(first), 1); }
            case "fire" -> { e.setRemainingFireTicks(200); e.hurt(level.damageSources().onFire(), 1); }
            case "air" -> e.setAirSupply(20);
            case "snowed" -> { level.setBlock(at(0, 0, 0), Blocks.POWDER_SNOW.defaultBlockState(), 18); e.isInPowderSnow = e.wasInPowderSnow = true; }
            case "young" -> e.setBaby(true);
            case "love" -> { for (Entity o : List.of(e, others.get(0))) if (o instanceof Animal a) { a.setAge(0); a.setInLove(null); } if (e instanceof TamableAnimal a) a.setTame(true, false); if (others.get(0) instanceof TamableAnimal a) a.setTame(true, false); if (e instanceof AbstractHorse h) { h.setTamed(true); ((AbstractHorse) others.get(0)).setTamed(true); } }
            case "tame" -> { if (e instanceof TamableAnimal a) { a.setTame(true, true); a.setOwnerUUID(first.getUUID()); } if (e instanceof AbstractHorse h) h.tameWithName((Player) first); if (e instanceof Fox f) { var m = Fox.class.getDeclaredMethod("addTrustedUUID", UUID.class); m.setAccessible(true); m.invoke(f, first.getUUID()); } }
            case "sit" -> { if (e instanceof TamableAnimal a) a.setOrderedToSit(true); }
            case "owner-hits" -> { first.tickCount = 200; first.setLastHurtMob(other(1)); }
            case "owner-hit" -> { first.tickCount = 200; first.setLastHurtByMob(other(1)); }
            case "owner-sleeps" -> { first.setPose(Pose.SLEEPING); first.setSleepingPos(at(4, 0, -4)); first.setPos(Vec3.atBottomCenterOf(at(4, 0, -4))); }
            case "ridden" -> first.startRiding(e, true);
            case "stared" -> { first.lookAt(net.minecraft.commands.arguments.EntityAnchorArgument.Anchor.EYES, e.getEyePosition()); }
            case "trades" -> { if (e instanceof net.minecraft.world.entity.npc.AbstractVillager v) v.setTradingPlayer((Player) first); }
            case "raid", "raid-won", "raid-banner" -> { if (e instanceof Raider r) {
                Raid raid = new Raid(1, level, at(6, 0, 6)); set(Raid.class, raid, "groupsSpawned", 1);
                var status = Vanilla.get(Class.forName("net.minecraft.world.entity.raid.Raid$RaidStatus"), null, is.equals("raid-won") ? "LOSS" : "ONGOING"); set(Raid.class, raid, "status", status);
                r.setCurrentRaid(raid); r.setWave(1); r.setCanJoinRaid(true); raid.addWaveMob(1, r, false);
                if (is.equals("raid-banner")) { var i = new ItemEntity(level, Watch.AT.x, Watch.AT.y, Watch.AT.z + 3, Raid.getLeaderBannerInstance(Vanilla.registries.lookupOrThrow(Registries.BANNER_PATTERN)), 0, 0, 0); i.setUUID(new UUID(9, 50)); level.addFreshEntity(i); r.setPatrolLeader(false); }
                for (Entity o : others) if (o instanceof Raider x) { x.setCurrentRaid(raid); x.setHealth(3); }
            } }
            case "patrol" -> { if (e instanceof PatrollingMonster p) { p.setPatrolLeader(true); p.setPatrolTarget(at(9, 0, 9)); set(PatrollingMonster.class, p, "patrolling", true); } }
            case "leashed" -> { if (others.get(0) instanceof Leashable l) l.setLeashedTo(others.get(1), true); }
            case "own" -> own(e);
            case "hero" -> first.addEffect(new net.minecraft.world.effect.MobEffectInstance(net.minecraft.world.effect.MobEffects.HERO_OF_THE_VILLAGE, 1000));
            case "asleep" -> { e.setPos(Vec3.atBottomCenterOf(at(4, 0, -4))); e.startSleeping(at(4, 0, -4)); }
            case "novice" -> { var v = (net.minecraft.world.entity.npc.Villager) e; v.setVillagerData(v.getVillagerData().setProfession(net.minecraft.world.entity.npc.VillagerProfession.FARMER)); }
            case "by-job" -> e.setPos(Vec3.atBottomCenterOf(at(-5, 0, 6)));
            case "by-bed" -> e.setPos(Vec3.atBottomCenterOf(at(5, 0, -4)));
            case "by-door" -> e.setPos(Vec3.atBottomCenterOf(at(-8, 0, 1)));
            case "offhand-gold" -> e.setItemInHand(InteractionHand.OFF_HAND, new ItemStack(Items.GOLD_INGOT));
            case "universal-anger" -> level.getGameRules().getRule(GameRules.RULE_UNIVERSAL_ANGER).set(true, Vanilla.server);
            case "normal", "hard" -> level.getServer().setDifficulty(Difficulty.byName(is), true);
            case "thunder" -> { level.setRainLevel(1); level.setThunderLevel(1); data.setRaining(true); data.setThundering(true); }
            // Somebody has taken each bed, bell and place of work there is, which makes it a village.
            case "village" -> { for (var one : level.getPoiManager().getInSquare(k -> k.is(PoiTypeTags.VILLAGE), Scene.MID, 48, PoiManager.Occupancy.HAS_SPACE).toList()) level.getPoiManager().take(k -> true, (k, p) -> p.equals(one.getPos()), one.getPos(), 1); }
            case "by-hive" -> e.setPos(Vec3.atBottomCenterOf(at(-2, 0, 5)));
            case "by-roof" -> e.setPos(Vec3.atBottomCenterOf(at(9, 0, -3)));
            // Three blocks down, and the others with it; who is in water knows it.
            case "deep" -> { for (Entity o : both(e)) { o.setPos(o.getX(), o.getY() - 3, o.getZ()); wet(o); } }
            // In water that lies below the sea's height.
            case "low" -> { e.setPos(e.getX(), e.getY() - 142, e.getZ()); wet(e); }
            case "knows-flower" -> { set(Bee.class, e, "savedFlowerPos", at(2, 0, -3)); set(Bee.class, e, "ticksWithoutNectarSinceExitingHive", 2401); }
            case "casts" -> set(SpellcasterIllager.class, e, "spellCastingTickCount", 60);
            case "blue" -> { for (Entity o : others) if (o instanceof Sheep w) w.setColor(DyeColor.BLUE); }
            case "faceplanted" -> call(Fox.class, e, "setFaceplanted", boolean.class, true);
            case "crouched" -> ((Fox) e).setIsCrouching(true);
            case "follows" -> ((AbstractSchoolingFish) e).startFollowing((AbstractSchoolingFish) first);
            case "leads" -> ((AbstractSchoolingFish) others.get(1)).startFollowing((AbstractSchoolingFish) first);
            case "strikes-owner" -> other(1).setLastHurtMob(first);
            case "swims" -> first.setSwimming(true);
            case "rows" -> { others.get(1).startRiding(others.get(0), true); ((Player) others.get(1)).zza = 1; }
            case "riding" -> e.startRiding(others.get(0), true);
            case "likes" -> e.getBrain().setMemory(MemoryModuleType.LIKED_PLAYER, first.getUUID());
            case "laden" -> ((net.minecraft.world.entity.npc.InventoryCarrier) e).getInventory().addItem(new ItemStack(Items.BREAD, 3));
            case "mates" -> e.getBrain().setMemory(MemoryModuleType.BREED_TARGET, (AgeableMob) first);
            case "slain" -> first.setHealth(0);
            case "celebrates" -> e.getBrain().setMemory(MemoryModuleType.CELEBRATE_LOCATION, at(4, 0, 6));
            case "dances" -> { ((net.minecraft.world.entity.monster.piglin.Piglin) e).setDancing(true); e.getBrain().setMemory(MemoryModuleType.DANCING, true); }
            case "angry" -> ((net.minecraft.world.entity.monster.warden.Warden) e).increaseAngerAt(first, 100, false);
            case "walks" -> {
                if (e.getNavigation() instanceof net.minecraft.world.entity.ai.navigation.GroundPathNavigation g) g.setCanOpenDoors(true);
                var path = e.getNavigation().createPath(at(0, 0, 5), 0);
                e.getNavigation().moveTo(path, 1);
                if (knows(e, MemoryModuleType.PATH)) e.getBrain().setMemory(MemoryModuleType.PATH, path);
            }
            case "raid-here" -> { @SuppressWarnings("unchecked") var all = (Map<Integer, Raid>) Vanilla.get(Raids.class, level.getRaids(), "raidMap"); all.put(1, ((Raider) e).getCurrentRaid()); }
            case "owned" -> { ((Vex) e).setOwner((Mob) first); ((Mob) first).setTarget(other(1)); }
            case "swoops" -> set(Phantom.class, e, "attackPhase", Vanilla.get(Class.forName("net.minecraft.world.entity.monster.Phantom$AttackPhase"), null, "SWOOP"));
            case "teamed" -> { var board = level.getScoreboard(); board.addPlayerToTeam(e.getScoreboardName(), board.addPlayerTeam("ours")); }
            case "led" -> { ((net.minecraft.world.entity.npc.WanderingTrader) first).setDespawnDelay(1000); ((Leashable) e).setLeashedTo(first, true); first.tickCount = 200; first.setLastHurtByMob(other(1)); }
            case "hated" -> ((net.minecraft.world.entity.npc.Villager) first).getGossips().add(other(1).getUUID(), net.minecraft.world.entity.ai.gossip.GossipType.MAJOR_NEGATIVE, 100);
            case "lazy", "worried", "weak" -> { ((Panda) e).setMainGene(Panda.Gene.valueOf(is.toUpperCase(Locale.ROOT))); ((Panda) e).setHiddenGene(Panda.Gene.valueOf(is.toUpperCase(Locale.ROOT))); }
            case "charging" -> ((net.minecraft.world.entity.boss.wither.WitherBoss) e).setInvulnerableTicks(220);
            case "raided", "raided-won" -> { var raid = new Raid(1, level, Scene.MID); set(Raid.class, raid, "status", Vanilla.get(Class.forName("net.minecraft.world.entity.raid.Raid$RaidStatus"), null, is.equals("raided") ? "ONGOING" : "VICTORY")); @SuppressWarnings("unchecked") var all = (Map<Integer, Raid>) Vanilla.get(Raids.class, level.getRaids(), "raidMap"); all.put(1, raid); }
            default -> {}
        }
        level.getServer().getWorldData().overworldData().setGameTime(NOW);
        level.setDayTime(sit.is.contains("night") ? NOW + 18000 : NOW + 1000);
        level.updateSkyBrightness();
    }
    static List<Entity> both(Entity e) { var out = new ArrayList<Entity>(others); out.add(0, e); return out; }
    static void call(Class<?> c, Object o, String f, Class<?> takes, Object v) throws Exception { var m = c.getDeclaredMethod(f, takes); m.setAccessible(true); m.invoke(o, v); }
    /** It knows that it is in water, and nothing else has come of it yet. */
    static void wet(Entity e) throws Exception { int fire = e.getRemainingFireTicks(); var m = Entity.class.getDeclaredMethod("updateInWaterStateAndDoFluidPushing"); m.setAccessible(true); m.invoke(e); e.setRemainingFireTicks(fire); }
    /** What of the world one try may have changed for the next. */
    static void calm() {
        ((Map<?, ?>) Vanilla.get(Raids.class, level.getRaids(), "raidMap")).clear();
        if (!again) return;
        level.getGameRules().getRule(GameRules.RULE_UNIVERSAL_ANGER).set(false, Vanilla.server);
        level.getServer().setDifficulty(Difficulty.EASY, true);
        level.setThunderLevel(0); level.getServer().getWorldData().overworldData().setThundering(false);
        var pois = level.getPoiManager();
        for (var p : pois.getInSquare(k -> true, Scene.MID, 48, PoiManager.Occupancy.IS_OCCUPIED).toList()) while (p.isOccupied()) pois.release(p.getPos());
        var team = level.getScoreboard().getPlayerTeam("ours"); if (team != null) level.getScoreboard().removePlayerTeam(team);
    }
    static boolean knows(LivingEntity e, MemoryModuleType<?> m) { return e.getBrain().getMemories().containsKey(m); }
    /** What only this kind has to have for some of its goals. */
    static void own(Mob e) throws Exception {
        switch (e) {
            case EnderMan m -> m.setCarriedBlock(Blocks.DIRT.defaultBlockState());
            case Bee b -> { if (b.getRandom() != null) { set(Bee.class, b, "hivePos", at(-3, 0, 5)); set(Bee.class, b, "savedFlowerPos", at(2, 0, -3)); var m = Bee.class.getDeclaredMethod("setHasNectar", boolean.class); m.setAccessible(true); m.invoke(b, true); } }
            case Turtle t -> { t.setHomePos(at(-5, 0, -7)); for (String n : List.of("setHasEgg")) { var m = Turtle.class.getDeclaredMethod(n, boolean.class); m.setAccessible(true); m.invoke(t, true); } }
            case Drowned d -> d.setItemSlot(EquipmentSlot.MAINHAND, new ItemStack(Items.TRIDENT));
            case AbstractSkeleton s -> { s.setItemSlot(EquipmentSlot.MAINHAND, new ItemStack(Items.BOW)); s.reassessWeaponGoal(); }
            case Illusioner i -> i.setItemSlot(EquipmentSlot.MAINHAND, new ItemStack(Items.BOW));
            case Pillager p -> p.setItemSlot(EquipmentSlot.MAINHAND, new ItemStack(Items.CROSSBOW));
            case net.minecraft.world.entity.monster.piglin.Piglin p -> p.setItemSlot(EquipmentSlot.MAINHAND, new ItemStack(Items.CROSSBOW));
            case Vindicator v -> { v.setCustomName(net.minecraft.network.chat.Component.literal("Johnny")); v.setItemSlot(EquipmentSlot.MAINHAND, new ItemStack(Items.IRON_AXE)); }
            case net.minecraft.world.entity.npc.WanderingTrader w -> { w.setWanderTarget(at(9, 0, 9)); w.restrictTo(at(9, 0, 9), 4); }
            case net.minecraft.world.entity.npc.Villager v -> { v.setVillagerData(v.getVillagerData().setProfession(net.minecraft.world.entity.npc.VillagerProfession.FARMER).setLevel(2)); }
            case Vex v -> { v.setBoundOrigin(at(0, 0, 0)); }
            case Panda p -> { p.setMainGene(Panda.Gene.PLAYFUL); p.setHiddenGene(Panda.Gene.PLAYFUL); }
            case Rabbit r -> set(Rabbit.class, r, "moreCarrotTicks", 0);
            case Dolphin d -> { d.setGotFish(true); d.setTreasurePos(at(8, 0, 8)); }
            case net.minecraft.world.entity.animal.goat.Goat g -> g.setScreamingGoat(true);
            case net.minecraft.world.entity.animal.allay.Allay a -> a.setItemInHand(InteractionHand.MAIN_HAND, new ItemStack(Items.APPLE));
            case PathfinderMob p -> p.restrictTo(at(9, 0, 0), 3);
            default -> {}
        }
    }

    // ---- what it remembers ----

    static final Pattern HAS = Pattern.compile("Present\\[memory=minecraft:([a-z_]+)\\]");
    /** What a behaviour has to remember to begin at all and nobody told it: the first of the others, or a spot of the yard. */
    static List<String> remember(Mob e, BehaviorControl<?> b) {
        var want = new LinkedHashSet<String>();
        var m = HAS.matcher(b.debugString());
        while (m.find()) want.add(m.group(1));
        if (b instanceof Behavior<?> x) {
            var entry = (Map<MemoryModuleType<?>, MemoryStatus>) Vanilla.get(Behavior.class, x, "entryCondition");
            // Java's own small maps have another order each time it starts: by name then.
            Set<String> too = entry instanceof com.google.common.collect.ImmutableMap ? new LinkedHashSet<>() : new TreeSet<>();
            entry.forEach((k, v) -> { if (v == MemoryStatus.VALUE_PRESENT) too.add(BuiltInRegistries.MEMORY_MODULE_TYPE.getKey(k).getPath()); });
            want.addAll(too);
        }
        var out = new ArrayList<String>();
        LivingEntity near = other(0);
        Brain<?> brain = e.getBrain();
        for (String k : want) {
            @SuppressWarnings("unchecked") var type = (MemoryModuleType<Object>) BuiltInRegistries.MEMORY_MODULE_TYPE.get(net.minecraft.resources.ResourceLocation.withDefaultNamespace(k));
            if (!knows(e, type) || brain.hasMemoryValue(type)) continue;
            Object[] v = switch (k) {
                case "attack_target", "avoid_target", "nearest_hostile", "nearest_attackable", "hurt_by_entity", "nearest_visible_zombified", "roar_target", "interaction_target", "ride_target" -> new Object[] { near, "first" };
                case "nearest_visible_nemesis" -> new Object[] { near instanceof Mob ? near : null, "first" };
                case "nearest_visible_adult", "breed_target" -> new Object[] { near instanceof AgeableMob ? near : null, "first" };
                case "tempting_player", "nearest_visible_player" -> new Object[] { near instanceof Player ? near : null, "first" };
                case "nearest_visible_baby_hoglin" -> new Object[] { near instanceof net.minecraft.world.entity.monster.hoglin.Hoglin ? near : null, "first" };
                case "nearest_visible_wanted_item" -> new Object[] { !others.isEmpty() && others.get(0) instanceof ItemEntity i ? i : null, "first" };
                case "angry_at" -> new Object[] { near == null ? null : near.getUUID(), "first" };
                // A fish is not sent up a beach.
                case "walk_target" -> new Object[] { new WalkTarget(deep ? at(4, -3, -4) : at(4, 0, 4), 1, 0), deep ? "4,-3,-4" : "4,0,4" };
                case "look_target" -> new Object[] { new BlockPosTracker(deep ? at(4, -3, -4) : at(4, 0, 4)), deep ? "4,-3,-4" : "4,0,4" };
                // The first round did not know of it.
                case "sniff_cooldown" -> again ? new Object[] { Unit.INSTANCE, "yes" } : new Object[] { null, "" };
                case "path" -> new Object[] { e.getNavigation().createPath(at(4, 0, 4), 0), "4,0,4" };
                case "home", "hiding_place" -> new Object[] { GlobalPos.of(level.dimension(), at(4, 0, -4)), "4,0,-4" };
                case "job_site", "potential_job_site" -> new Object[] { GlobalPos.of(level.dimension(), at(-6, 0, 6)), "-6,0,6" };
                case "meeting_point" -> new Object[] { GlobalPos.of(level.dimension(), at(-6, 0, 4)), "-6,0,4" };
                case "nearest_repellent", "disturbance_location", "celebrate_location", "breeze_jump_target", "sniffer_sniffing_target" -> new Object[] { at(3, 0, 2), "3,0,2" };
                case "ram_target" -> new Object[] { Vec3.atBottomCenterOf(at(0, 0, 4)), "0,0,4" };
                case "play_dead_ticks", "gaze_cooldown_ticks", "long_jump_cooling_down", "temptation_cooldown_ticks", "ram_cooldown_ticks", "item_pickup_cooldown_ticks", "liked_noteblock_cooldown_ticks" -> new Object[] { 20, "20" };
                case "heard_bell_time" -> new Object[] { NOW, "now" };
                case "is_pregnant", "is_in_water", "is_sniffing", "is_emerging", "dig_cooldown", "recent_projectile", "breeze_shoot", "breeze_leaving_water" -> new Object[] { Unit.INSTANCE, "yes" };
                case "admiring_item", "is_panicking", "is_tempted", "long_jump_mid_jump", "sniffer_digging", "sniffer_happy", "dancing", "pacified", "danger_detected_recently" -> new Object[] { true, "yes" };
                default -> { missing.add(k); yield new Object[] { null, "" }; }
            };
            if (v[0] == null) continue;
            brain.setMemory(type, v[0]);
            out.add(k + ":" + v[1]);
        }
        return out;
    }
    static boolean again, deep;

    static final Pattern NAMES = Pattern.compile("(?:Present|Absent|Registered)\\[memory=minecraft:([a-z_]+)\\]");
    /** The memories a behaviour itself names, which it may fill, change or forget: most do nothing else. Left out is what the senses fill, and lists and paths. */
    static List<String> tells(BehaviorControl<?> b) {
        var out = new TreeSet<String>();
        var m = NAMES.matcher(b.debugString());
        while (m.find()) out.add(m.group(1));
        if (b instanceof Behavior<?> x) ((Map<MemoryModuleType<?>, MemoryStatus>) Vanilla.get(Behavior.class, x, "entryCondition")).keySet().forEach(k -> out.add(BuiltInRegistries.MEMORY_MODULE_TYPE.getKey(k).getPath()));
        out.removeIf(k -> Pattern.compile("^(nearest_|visible_|nearby_|secondary_|hurt_by)|^(mobs|path|doors_to_close|unreachable_tongue_targets|sniffer_explored_positions)$").matcher(k).find());
        return List.copyOf(out);
    }
    /** What it has in mind under each of these names: whom by kind, where from the middle, a number, or `yes`; and for how long still, where that is set. */
    static Map<String, String> knows(LivingEntity e, List<String> names) {
        var out = new TreeMap<String, String>();
        e.getBrain().getMemories().forEach((k, v) -> {
            String name = BuiltInRegistries.MEMORY_MODULE_TYPE.getKey(k).getPath();
            if (!names.contains(name) || v.isEmpty()) return;
            Object o = ((ExpirableValue<?>) v.get()).getValue();
            String said = switch (o) {
                case WalkTarget w -> Watch.rel(w.getTarget().currentBlockPosition()) + "~" + Watch.number(w.getSpeedModifier()) + "~" + w.getCloseEnoughDist();
                case PositionTracker p -> Watch.rel(p.currentBlockPosition());
                case GlobalPos p -> Watch.rel(p.pos());
                case BlockPos p -> Watch.rel(p);
                case Vec3 p -> Watch.rel(BlockPos.containing(p));
                case Entity who -> Watch.kind(who);
                case UUID who -> "somebody";
                case Integer n -> "" + n;
                case Boolean is -> is ? "yes" : "no";
                default -> "yes";
            };
            out.put("knows." + name, said + (((ExpirableValue<?>) v.get()).canExpire() ? "~for:" + ((ExpirableValue<?>) v.get()).getTimeToLive() : ""));
        });
        return out;
    }
    static List<String> told = List.of();
    static final Set<String> missing = new TreeSet<>();

    // ---- one mind, one thing in it ----

    interface Mind { boolean step(long now) throws Exception; }
    static String spans(BitSet at) {
        var out = new ArrayList<String>();
        for (int a = at.nextSetBit(0); a >= 0; ) { int b = at.nextClearBit(a); out.add(b - 1 == a ? "" + a : a + "-" + (b - 1)); a = at.nextSetBit(b); }
        return out.isEmpty() ? "never" : String.join(",", out);
    }
    static List<String> remembered = List.of();
    static boolean ran;
    static long lives, took;
    static Map<String, String> live(EntityType<?> t, String goal, Sit sit, long seed) throws Exception {
        try {
            Mob e = (Mob) AskMobs.make(t, seed, 0, 0);
            var mind = new Object[1];
            String[] w = goal.split(" ", 4);
            deep = sit.is.contains("deep"); Watch.low = sit.is.contains("low");
            if (!w[1].equals("brain")) {
                var does = (GoalSelector) Vanilla.get(Mob.class, e, "goalSelector"); var aims = (GoalSelector) Vanilla.get(Mob.class, e, "targetSelector");
                apply(e, sit);
                var kept = new ArrayList<WrappedGoal>();
                for (var s : List.of(does, aims)) s.getAvailableGoals().removeIf(g -> { boolean it = (s == does) == w[1].equals("does") && (g.getPriority() + " " + g.getGoal().getClass().getName().replaceAll(".*\\.", "")).equals(goal.substring(w[0].length() + w[1].length() + 2)); if (it) kept.add(g); return !it; });
                // These begin by counting down from a number no seed reaches.
                if (sit.is.contains("soon")) for (var g : kept) switch (g.getGoal()) {
                    case FollowFlockLeaderGoal f -> set(FollowFlockLeaderGoal.class, f, "nextStartTick", 10);
                    case Goal f when f.getClass().getName().endsWith("Fox$SleepGoal") -> set(f.getClass(), f, "countdown", 10);
                    default -> {}
                }
                mind[0] = (Mind) now -> kept.stream().anyMatch(WrappedGoal::isRunning);
                remembered = told = List.of();
            } else {
                for (var s : List.of("goalSelector", "targetSelector")) ((GoalSelector) Vanilla.get(Mob.class, e, s)).removeAllGoals(g -> true);
                @SuppressWarnings("unchecked") var by = (Map<Integer, Map<Activity, Set<BehaviorControl<LivingEntity>>>>) (Map<?, ?>) Vanilla.get(Brain.class, e.getBrain(), "availableBehaviorsByPriority");
                var all = new LinkedHashMap<String, BehaviorControl<LivingEntity>>();
                by.forEach((p, m) -> m.forEach((a, set) -> set.forEach(b -> { String said = AskList.plain(w[0] + " brain " + p + " " + a + " " + b.debugString()), n = said; for (int i = 2; all.containsKey(n); i++) n = said + " (" + i + ")"; all.put(n, b); })));
                var b = all.get(goal);
                if (b == null) throw new IllegalStateException("no " + goal + " in " + all.keySet());
                AskMobs.dice(e, seed);
                apply(e, sit);
                by.clear();
                var senses = Brain.class.getDeclaredMethod("tickSensors", ServerLevel.class, LivingEntity.class); senses.setAccessible(true); senses.invoke(e.getBrain(), level, e);
                remembered = remember(e, b);
                told = again ? tells(b) : List.of();
                mind[0] = (Mind) now -> {
                    boolean began = false;
                    if (b.getStatus() == Behavior.Status.STOPPED) began = b.tryStart(level, e, now);
                    boolean at = began || b.getStatus() == Behavior.Status.RUNNING;
                    if (b.getStatus() == Behavior.Status.RUNNING) b.tickOrStop(level, e, now);
                    return at;
                };
            }
            AskMobs.dice(e, seed);
            Watch.start(e);
            var knew = knows(e, told);
            lives++;
            long from = System.nanoTime();
            var when = new BitSet();
            var data = level.getServer().getWorldData().overworldData();
            for (int n = 1; n <= sit.ticks && !e.isRemoved(); n++) {
                data.setGameTime(NOW + n);
                boolean brained = w[1].equals("brain");
                if (brained && ((Mind) mind[0]).step(NOW + n)) when.set(n);
                e.setOldPosAndRot(); e.tickCount++; e.tick();
                if (!brained && ((Mind) mind[0]).step(NOW + n)) when.set(n);
            }
            took += System.nanoTime() - from;
            ran = !when.isEmpty();
            var seen = Watch.seen(e, null);
            // Most of what a goal does ends in where the mob looks.
            var now = knows(e, told);
            now.forEach((k, v) -> { if (!v.equals(knew.get(k))) seen.put(k, v); });
            for (String k : knew.keySet()) if (!now.containsKey(k)) seen.put(k, "gone");
            seen.put("ran", spans(when));
            seen.put("looks", Watch.number(e.getYHeadRot()) + "," + Watch.number(e.getXRot()));
            return seen;
        } finally { calm(); AskMobs.clean(); }
    }

    public static void main(String[] args) throws Exception { run("goals", args); }
    /** The goals of the mobs that have goals, or (AskBrains) the behaviours of those that have a brain. */
    static void run(String family, String[] args) throws Exception {
        boolean brains = family.equals("brains");
        Vanilla.boot(Path.of(System.getProperty("java.io.tmpdir"), "world"));
        level = AskMobs.level = Scene.level;
        Scene.open(family, args[0]);
        Watch.listen();
        String only = args.length > 1 ? args[1] : "";
        var names = new LinkedHashMap<String, EntityType<?>>();
        for (EntityType<?> t : BuiltInRegistries.ENTITY_TYPE) if (t != EntityType.PLAYER && t.create(level) instanceof Mob m) {
            for (String list : List.of("does", "targets")) for (WrappedGoal g : ((GoalSelector) Vanilla.get(Mob.class, m, list.equals("does") ? "goalSelector" : "targetSelector")).getAvailableGoals()) names.put(name(t) + " " + list + " " + g.getPriority() + " " + g.getGoal().getClass().getName().replaceAll(".*\\.", ""), t);
            @SuppressWarnings("unchecked") var by = (Map<Integer, Map<Activity, Set<BehaviorControl<?>>>>) (Map<?, ?>) Vanilla.get(Brain.class, m.getBrain(), "availableBehaviorsByPriority");
            by.forEach((p, x) -> x.forEach((a, set) -> set.forEach(b -> { String said = AskList.plain(name(t) + " brain " + p + " " + a + " " + b.debugString()), n = said; for (int i = 2; names.containsKey(n); i++) n = said + " (" + i + ")"; names.put(n, t); })));
        }
        names.keySet().removeIf(n -> n.split(" ")[1].equals("brain") != brains);
        System.out.println(names.size() + " goals");
        var stone = Blocks.STONE.defaultBlockState();
        var pool = new Scene().fill(-8, -5, -8, 8, -5, 8, stone).fill(-8, -4, -8, 8, -1, 8, Blocks.WATER.defaultBlockState()).fill(5, -4, 5, 8, -1, 8, Blocks.SAND.defaultBlockState()).put(3, -4, 3, Blocks.MAGMA_BLOCK.defaultBlockState());
        var scary = new Scene().fill(-8, -1, -8, 8, -1, 8, Blocks.NETHERRACK.defaultBlockState()).put(2, 0, 2, Blocks.SOUL_TORCH.defaultBlockState()).put(-2, 0, 2, Blocks.WARPED_FUNGUS.defaultBlockState()).fill(-6, -1, -6, -4, -1, -4, Blocks.LAVA.defaultBlockState());
        var idle = new TreeSet<String>();
        var woke = new HashMap<String, Integer>();
        for (var scene : List.of(yard(), pool, scary)) {
            scene.lay();
            String where = scene == pool ? "pool" : scene.toString();
            for (var g : names.entrySet()) {
                if (!g.getKey().contains(only) || woke.getOrDefault(g.getKey(), 0) >= 4) continue;
                // The pool is for who swims and for what the yard did not wake, the frightening place for who is frightened there.
                boolean swims = g.getValue().getCategory().getName().contains("water") || g.getValue().getCategory().getName().equals("axolotls") || Pattern.compile("Float|Swim|Water|Breath|swim|Land|turtle|drowned|guardian|frog|dolphin").matcher(g.getKey()).find();
                if (scene == pool && !swims && woke.containsKey(g.getKey())) continue;
                if (scene == scary && !Pattern.compile("piglin|hoglin|strider").matcher(g.getKey()).find()) continue;
                var said = new HashSet<String>();
                boolean slept = false;
                for (Sit sit : sits(g.getValue(), g.getKey())) for (int n = 0; n < (goal(g.getKey(), sit) ? 40 : !sit.is.isEmpty() ? 1 : sit.with.equals("player@0,3") || sit.with.isEmpty() ? 40 : 1); n++) {
                    if (woke.getOrDefault(g.getKey(), 0) >= 4) break;
                    long seed = Scene.seed(n);
                    ran = false;
                    Map<String, String> first;
                    try { first = live(g.getValue(), g.getKey(), sit, seed); }
                    catch (Exception x) { var c = x instanceof InvocationTargetException && x.getCause() != null ? x.getCause() : x; Watch.refused.merge(g.getKey().split(" ")[0] + ": " + c.getClass().getSimpleName() + " " + c.getMessage() + " " + (c.getStackTrace().length > 0 ? c.getStackTrace()[0] : ""), 1, Integer::sum); break; }
                    boolean did = ran;
                    // Once where nothing comes of it, and up to four ways in which something does.
                    if (!did && (slept || scene != yardOf(scene))) continue;
                    if (!said.add(Watch.line(first))) break;
                    String sure = Watch.thrice(g.getKey(), first, () -> live(g.getValue(), g.getKey(), sit, seed));
                    // Nor is it asked where even whether it did anything is chance.
                    if (sure == null || sure.contains("ran=?")) break;
                    if (did) { woke.merge(g.getKey(), 1, Integer::sum); ways.computeIfAbsent(g.getKey(), k -> new ArrayList<>()).add(new Way(scene == pool ? "pool" : scene == scary ? "scary" : "yard", sit, 1, 1)); } else slept = true;
                    answers.computeIfAbsent(g.getKey(), k -> new HashSet<>()).add(sure);
                    Scene.question("goal/" + g.getKey().replace(' ', '~'), "seed=" + seed + sit.told() + (remembered.isEmpty() ? "" : " memory=" + String.join(",", remembered)), sure);
                    break;
                }
            }
            System.out.println("a scene: " + Scene.questions + " questions, " + lives + " lives of " + took / Math.max(1, lives) / 1000 + " us");
        }
        wakeAll(names, only, woke, yard(), pool, scary);
        for (String n : names.keySet()) if (n.contains(only) && !woke.containsKey(n)) System.out.println((never(n) == null ? "never woke: " : "nothing can wake, " + never(n) + ": ") + n);
        Watch.refused.entrySet().stream().sorted((a, b) -> b.getValue() - a.getValue()).limit(50).forEach(e -> System.out.println("vanilla cannot: " + e.getValue() + "x " + e.getKey()));
        System.out.println(missing + " are memories nobody fills; " + Watch.unsteady + " values hang on dice no seed reaches");
        Scene.close(family);
        Runtime.getRuntime().halt(0);
    }
    // ---- what wakes those the first round did not ----

    /** One more try: in which scene, how many seeds are looked through for one that wakes it, and how many such are kept. */
    record Way(String where, Sit sit, int seeds, int keep) {}
    static final Map<String, List<Way>> ways = new HashMap<>();
    static final Map<String, Set<String>> answers = new HashMap<>();

    /** What no situation can wake, and by which of vanilla's own lines. Nothing anybody answers of these proves anything. */
    static String never(String goal) {
        String who = goal.split(" ")[0];
        if (goal.endsWith("BreedGoal") && Set.of("mule", "skeleton_horse", "zombie_horse").contains(who)) return "BreedGoal wants a partner and AbstractHorse.canMate is always false";
        if (goal.contains("ObtainRaidLeaderBannerGoal") && Set.of("ravager", "witch").contains(who)) return "its canBeLeader is always false";
        if (goal.equals("wither_skeleton does 3 FleeSunGoal")) return "FleeSunGoal wants it on fire, and what fire does not harm never is";
        return null;
    }

    static Map<String, Scene> places(Scene yard, Scene pool, Scene scary) {
        var out = new LinkedHashMap<String, Scene>();
        out.put("yard", yard); out.put("pool", pool); out.put("scary", scary);
        var stone = Blocks.STONE.defaultBlockState(); var grass = Blocks.GRASS_BLOCK.defaultBlockState();
        // A wall with a door in it, and nothing to walk on past its ends.
        var door = Blocks.OAK_DOOR.defaultBlockState();
        out.put("wall", new Scene().fill(-3, -1, -3, 3, -1, 7, grass).fill(-3, 0, 2, 3, 2, 2, stone).put(0, 0, 2, door).put(0, 1, 2, door.setValue(DoorBlock.HALF, DoubleBlockHalf.UPPER)));
        // Bamboo close by.
        out.put("grove", new Scene().fill(-10, -1, -10, 10, -1, 10, grass).fill(-3, 0, 3, -2, 2, 3, Blocks.BAMBOO.defaultBlockState()));
        // Bare rock, half of it under a roof that keeps the light out.
        out.put("cave", new Scene().fill(-12, -1, -12, 12, -1, 12, stone).fill(3, 0, -11, 12, 3, 11, stone).fill(4, 0, -10, 12, 2, 10, Blocks.AIR.defaultBlockState()).fill(3, 0, -2, 3, 2, 2, Blocks.AIR.defaultBlockState()));
        // Water two deep and a beach.
        out.put("shore", new Scene().fill(-8, -3, -8, 8, -3, 8, stone).fill(-8, -2, -8, 8, -1, 2, Blocks.WATER.defaultBlockState()).fill(-8, -2, 3, 8, -1, 8, Blocks.SAND.defaultBlockState()));
        // A bed three blocks below a ledge: a cat looks for one everywhere but on its own floor.
        var bed = Blocks.WHITE_BED.defaultBlockState().setValue(BedBlock.FACING, Direction.SOUTH);
        out.put("ledge", new Scene().fill(-8, -4, -8, 8, -4, 8, grass).fill(-1, -3, -1, 1, -1, 1, stone).put(4, -3, 2, bed).put(4, -3, 3, bed.setValue(BedBlock.PART, BedPart.HEAD)));
        // Bells and nothing else of a village: which of several kinds of place is found first hangs on where the kinds lie in memory.
        out.put("hamlet", new Scene().fill(-12, -1, -12, 12, -1, 12, grass).put(-7, 0, 4, Blocks.BELL.defaultBlockState()).put(8, 0, -6, Blocks.BELL.defaultBlockState()).fill(-3, 0, -2, -3, 1, 6, stone));
        // A bell two chunk sections up: near a village and not in it.
        out.put("below", new Scene().fill(-12, -1, -12, 12, -1, 12, grass).put(-6, 25, -6, stone).put(-6, 26, -6, Blocks.BELL.defaultBlockState()));
        // Water deep under the scene, where the sea would be over it.
        out.put("sea", new Scene().fill(-14, -149, -14, 14, -125, 14, Blocks.AIR.defaultBlockState()).fill(-8, -149, -8, 8, -149, 8, stone).fill(-8, -148, -8, 8, -141, 8, Blocks.WATER.defaultBlockState()));
        return out;
    }

    /** What wakes this one, by what its own code waits for. */
    static List<Way> wakers(EntityType<?> t, String goal) {
        var out = new ArrayList<Way>();
        String own = name(t), what = goal.substring(own.length() + 1).replaceAll("^(does|targets) \\d+ (.*\\$)?", "");
        boolean brain = goal.contains(" brain ");
        java.util.function.BiConsumer<String, Sit> one = (where, sit) -> out.add(new Way(where, sit, 20, 1));
        if (never(goal) != null) {
            if (what.equals("BreedGoal")) one.accept("yard", Sit.of(own + "@2,1", "love"));
            if (what.contains("Banner")) one.accept("yard", Sit.of("", "raid-banner"));
            if (what.equals("FleeSunGoal")) one.accept("cave", Sit.of("", "fire"));
            return out;
        }
        if (!brain) switch (what) {
            case "BeeEnterHiveGoal" -> { one.accept("yard", Sit.of("", "own", "by-hive")); one.accept("yard", Sit.of("", "own", "by-hive", "night")); }
            case "BeeGoToKnownFlowerGoal" -> { one.accept("yard", Sit.of("", "knows-flower")); one.accept("yard", Sit.of("", "knows-flower").lives(120)); }
            case "ResetUniversalAngerTargetGoal" -> { one.accept("yard", Sit.of("player@0,3", "universal-anger", "hurt")); one.accept("yard", Sit.of("player@0,3+" + own + "@3,2", "universal-anger", "hurt", "target")); }
            case "MoveTowardsRestrictionGoal" -> out.add(new Way("yard", Sit.of("", "own"), 60, 2));
            case "CatLieOnBedGoal" -> { one.accept("ledge", Sit.of("player@0,0", "tame")); one.accept("ledge", Sit.of("player@0,0", "tame").lives(160)); }
            case "SpiderTargetGoal" -> { String whom = goal.contains(" 3 ") ? "iron_golem" : "player"; out.add(new Way("yard", Sit.of(whom + "@0,4", "night"), 60, 2)); one.accept("yard", Sit.of(whom + "@0,8", "night").lives(100)); }
            case "FollowFlockLeaderGoal" -> { one.accept("pool", Sit.of(own + "@3,2", "deep", "follows")); one.accept("pool", Sit.of(own + "@2,-3+" + own + "@-3,-3", "deep", "leads", "soon").lives(100)); one.accept("pool", Sit.of(own + "@5,-5", "deep", "follows").lives(100)); }
            case "AvoidEntityGoal" -> { if (own.equals("dolphin")) { one.accept("pool", Sit.of("guardian@0,4", "deep")); one.accept("pool", Sit.of("guardian@-2,3", "deep")); } }
            case "BreathAirGoal" -> { one.accept("pool", Sit.of("", "deep", "air")); one.accept("yard", Sit.of("", "air")); }
            case "DolphinSwimWithPlayerGoal" -> { one.accept("pool", Sit.of("player@0,5", "deep", "swims")); one.accept("pool", Sit.of("player@2,1", "deep", "swims")); }
            case "FollowBoatGoal" -> { one.accept("pool", Sit.of("boat@0,4+player@0,4", "rows")); one.accept("pool", Sit.of("boat@3,2+player@3,2", "rows").lives(100)); }
            case "RandomStandGoal" -> out.add(new Way("yard", Sit.of("").lives(1000), 150, 2));
            case "DrownedAttackGoal" -> { one.accept("yard", Sit.of("player@0,3", "target", "night")); one.accept("yard", Sit.of("villager@0,6", "target", "night").lives(100)); one.accept("pool", Sit.of("player@0,5", "deep", "target")); }
            case "DrownedGoToBeachGoal" -> out.add(new Way("shore", Sit.of("", "night").lives(420), 20, 3));
            case "DrownedSwimUpGoal" -> out.add(new Way("sea", Sit.of("", "low", "night").lives(100), 20, 2));
            case "EndermanLeaveBlockGoal" -> out.add(new Way("yard", Sit.of("", "own").lives(100), 2000, 3));
            case "EvokerCastingSpellGoal", "SpellcasterCastingSpellGoal" -> { one.accept("yard", Sit.of("", "casts")); one.accept("yard", Sit.of("player@5,3", "casts", "target").lives(80)); }
            case "EvokerWololoSpellGoal" -> { one.accept("yard", Sit.of("sheep@0,4", "blue")); one.accept("yard", Sit.of("sheep@0,4+sheep@4,2+sheep@-4,-2", "blue").lives(100)); }
            case "IllusionerBlindnessSpellGoal" -> { one.accept("yard", Sit.of("player@0,5", "hard", "target")); one.accept("yard", Sit.of("player@4,5", "hard", "target").lives(100)); }
            case "FaceplantGoal" -> { one.accept("yard", Sit.of("", "faceplanted")); one.accept("yard", Sit.of("", "faceplanted").lives(80)); }
            case "StalkPreyGoal" -> { one.accept("yard", Sit.of("chicken@0,8", "target")); one.accept("yard", Sit.of("rabbit@-2,-9", "target").lives(80)); }
            case "FoxPounceGoal" -> { one.accept("yard", Sit.of("chicken@0,4", "target", "crouched").lives(60)); one.accept("yard", Sit.of("rabbit@4,3", "target", "crouched").lives(80)); }
            case "SeekShelterGoal" -> { one.accept("cave", Sit.of("", "thunder")); one.accept("cave", Sit.of("").lives(160)); }
            case "SleepGoal" -> { one.accept("yard", Sit.of("", "by-roof", "soon")); one.accept("yard", Sit.of("fox@8,1", "by-roof", "soon").lives(100)); }
            case "FoxStrollThroughVillageGoal" -> out.add(new Way("yard", Sit.of("", "village", "night").lives(100), 300, 3));
            case "DefendTrustedTargetGoal" -> out.add(new Way("yard", Sit.of("player@0,4+zombie@3,3", "tame", "owner-hit", "strikes-owner"), 60, 3));
            case "MoveThroughVillageGoal" -> out.add(new Way("hamlet", Sit.of("", "village", "night").lives(100), 20, 3));
            case "MoveBackToVillageGoal" -> out.add(new Way("below", Sit.of("", "village").lives(100), 60, 3));
            case "OfferFlowerGoal" -> { out.add(new Way("yard", Sit.of("villager@0,3").lives(100), 4000, 1)); out.add(new Way("yard", Sit.of("villager@4,1").lives(500), 1000, 1)); }
            case "DefendVillageTargetGoal" -> { one.accept("yard", Sit.of("villager@2,2+player@0,5", "hated")); one.accept("yard", Sit.of("villager@-3,-3+player@8,2", "hated")); }
            case "PandaBreedGoal" -> { one.accept("grove", Sit.of(own + "@2,1", "love")); one.accept("grove", Sit.of(own + "@6,1", "love").lives(160)); }
            case "PandaAvoidGoal" -> { one.accept("yard", Sit.of("player@0,3", "worried")); one.accept("yard", Sit.of("zombie@2,2", "worried").lives(100)); }
            case "PandaLieOnBackGoal" -> out.add(new Way("yard", Sit.of("", "lazy").lives(100), 200, 3));
            case "PandaSneezeGoal" -> { out.add(new Way("yard", Sit.of("", "weak", "young").lives(100), 300, 3)); }
            case "LandOnOwnersShoulderGoal" -> { one.accept("yard", Sit.of("player@0,3", "tame").lives(240)); one.accept("yard", Sit.of("player@0,0", "tame").lives(240)); }
            case "PhantomSweepAttackGoal" -> { one.accept("yard", Sit.of("player@0,6", "target", "swoops", "night")); one.accept("yard", Sit.of("player@0,1", "target", "swoops", "night")); one.accept("yard", Sit.of("player@0,6+cat@3,3", "target", "swoops", "night")); }
            case "HoldGroundAttackGoal" -> { one.accept("yard", Sit.of("player@0,11+pillager@2,2", "target", "patrol")); one.accept("yard", Sit.of("player@0,4", "target", "patrol")); }
            case "LookAtPlayerGoal" -> { if (own.equals("ravager")) for (String k : List.of("villager@0,4", "iron_golem@4,2")) out.add(new Way("yard", Sit.of(k), 100, 2)); }
            case "ShulkerDefenseAttackGoal" -> { one.accept("yard", Sit.of("zombie@0,4", "teamed")); one.accept("yard", Sit.of("villager@0,3+creeper@5,5", "teamed").lives(80)); }
            case "VexCopyOwnerTargetGoal" -> { one.accept("yard", Sit.of("evoker@3,3+player@0,5", "owned")); one.accept("yard", Sit.of("evoker@3,3+villager@-4,5", "owned")); }
            case "RaiderOpenDoorGoal" -> { one.accept("wall", Sit.of("", "raid", "raid-here", "walks")); one.accept("wall", Sit.of("", "raid", "raid-here", "walks").lives(100)); }
            case "VindicatorBreakDoorGoal" -> { one.accept("wall", Sit.of("", "normal", "raid", "raid-here", "walks").lives(100)); one.accept("wall", Sit.of("", "normal", "raid", "raid-here", "walks").lives(320)); }
            case "WitherDoNothingGoal" -> { one.accept("yard", Sit.of("", "charging")); one.accept("yard", Sit.of("player@0,5", "charging", "target").lives(80)); }
            case "TraderLlamaDefendWanderingTraderGoal" -> { one.accept("yard", Sit.of("wandering_trader@2,2+zombie@0,5", "led")); one.accept("yard", Sit.of("wandering_trader@-3,1+player@4,5", "led")); }
            case "FloatGoal" -> { if (own.equals("parrot") || own.equals("enderman")) { out.add(new Way("pool", Sit.of("", "deep"), 60, 2)); } }
            default -> {}
        } else if (what.contains(" Swim")) { one.accept("pool", Sit.of("", "deep")); one.accept("pool", Sit.of("", "deep").lives(100)); }
        else if (what.contains("GoAndGiveItemsToTarget")) { one.accept("yard", Sit.of("player@0,2", "likes", "laden")); one.accept("yard", Sit.of("player@0,8", "likes", "laden")); }
        else if (what.contains("StayCloseToTarget")) { one.accept("yard", Sit.of("player@-12,-12", "likes")); one.accept("yard", Sit.of("player@12,-12", "likes")); }
        else if (what.contains("EraseMemoryIf")) { if (!own.equals("piglin")) { one.accept("yard", Sit.of(own + "@2,1", "mates", "target")); one.accept("yard", Sit.of(own + "@4,-1", "mates", "target")); } }
        else if (what.contains("InteractWithDoor")) { one.accept("wall", Sit.of("", "walks")); one.accept("wall", Sit.of("", "walks").lives(100)); one.accept("wall", Sit.of(own + "@1,1", "walks").lives(100)); }
        else if (what.contains("CopyMemoryWithExpiry")) { if (what.contains("nemesis")) { one.accept("yard", Sit.of("wither_skeleton@0,4", "young")); one.accept("yard", Sit.of("wither@4,6", "young")); } if (what.contains("baby_hoglin")) one.accept("yard", Sit.of("hoglin@0,3", "young", "others-young").lives(900)); }
        else if (what.contains("StartCelebratingIfTargetDead")) { one.accept("yard", Sit.of("hoglin@0,3", "target", "slain")); one.accept("yard", Sit.of("player@2,3", "target", "slain")); }
        else if (what.contains("SetEntityLookTarget]") && own.equals("piglin")) { one.accept("yard", Sit.of("player@0,5:gold_ingot")); one.accept("yard", Sit.of("player@4,3:gold_block")); }
        else if (what.contains("ForceUnmount")) { one.accept("yard", Sit.of("boat@0,0", "riding")); one.accept("yard", Sit.of("horse@0,0", "riding")); }
        else if (what.contains("DismountOrSkipMounting")) { one.accept("yard", Sit.of("hoglin@0,0", "riding")); one.accept("yard", Sit.of("hoglin@0,0", "others-young", "young", "riding", "hurt")); one.accept("yard", Sit.of("hoglin@0,11", "others-young", "young")); }
        else if (own.equals("piglin") && what.startsWith("brain 12 ride")) { one.accept("yard", Sit.of("hoglin@0,0+player@0,4", "others-young", "young", "riding")); one.accept("yard", Sit.of("hoglin@0,0+piglin@3,3", "others-young", "young", "riding")); }
        else if (own.equals("piglin") && what.startsWith("brain 13 celebrate")) { one.accept("yard", Sit.of("", "celebrates")); one.accept("yard", Sit.of("piglin@2,2", "celebrates", "night")); }
        else if (own.equals("piglin") && what.startsWith("brain 14 celebrate")) { one.accept("yard", Sit.of("", "celebrates", "dances")); one.accept("yard", Sit.of("piglin@2,2", "celebrates", "dances")); }
        else if (Pattern.compile("^hoglin brain 14 fight|^zoglin brain 12 fight").matcher(goal).find()) { one.accept("yard", Sit.of("player@0,1", "young", "target")); one.accept("yard", Sit.of("villager@1,0", "young", "target")); }
        else if (what.contains("FinishedDigging")) { one.accept("yard", Sit.of("")); one.accept("yard", Sit.of("").lives(80)); }
        else if (own.equals("tadpole") && what.contains("MoveToTargetSink")) { one.accept("pool", Sit.of("", "deep")); one.accept("pool", Sit.of("", "deep").lives(120)); }
        else if (what.contains("SleepInBed")) { one.accept("yard", Sit.of("", "by-bed", "night")); one.accept("yard", Sit.of("", "asleep", "night")); }
        else if (what.contains("GiveGiftToHero")) { one.accept("yard", Sit.of("player@0,3", "hero").lives(660)); one.accept("yard", Sit.of("player@0,4", "novice", "hero").lives(660)); one.accept("yard", Sit.of("player@0,3", "young", "hero").lives(660)); }
        else if (what.contains("SetRoarTarget")) { one.accept("yard", Sit.of("player@0,4", "angry")); one.accept("yard", Sit.of("villager@3,-4", "angry")); }
        else if (own.equals("axolotl") && what.contains("StartAttacking")) { one.accept("pool", Sit.of("drowned@0,3", "deep")); one.accept("pool", Sit.of("cod@3,2", "deep")); }
        return out;
    }

    /** The second round: every one in the ways made for it, and then with other dice, and for longer where little was seen of it. */
    static void wakeAll(Map<String, EntityType<?>> names, String only, Map<String, Integer> woke, Scene yard, Scene pool, Scene scary) throws Exception {
        again = true;
        var mine = new HashMap<String, List<Way>>();
        for (var g : names.entrySet()) {
            var all = new ArrayList<>(wakers(g.getValue(), g.getKey()));
            // These give the villager a whole new mind, whose dice no seed reaches: what the first round was told is all that holds still.
            if (Pattern.compile("AssignProfessionFromJobSite|ResetProfession").matcher(g.getKey()).find()) { mine.put(g.getKey(), all); continue; }
            var first = ways.getOrDefault(g.getKey(), List.of());
            int had = first.size();
            // Who woke in few ways is asked again in those, and watched for longer; who woke in many, with other dice once.
            for (Way w : first) { all.add(new Way(w.where, w.sit, w.sit.told().isEmpty() ? 60 : 20, had == 1 ? 3 : had == 2 ? 2 : 1)); if (had < 3) all.add(new Way(w.where, w.sit.lives(120), 20, 1)); if (had >= 3) break; }
            mine.put(g.getKey(), all);
        }
        for (var place : places(yard, pool, scary).entrySet()) {
            place.getValue().lay();
            for (var g : names.entrySet()) if (g.getKey().contains(only)) for (Way way : mine.get(g.getKey())) {
                if (!way.where.equals(place.getKey())) continue;
                int kept = 0;
                // With the first of the seeds the first round has asked it already.
                for (int n = ways.getOrDefault(g.getKey(), List.of()).stream().anyMatch(w -> w.sit.equals(way.sit)) ? 1 : 0; n < way.seeds && kept < way.keep; n++) {
                    long seed = Scene.seed(n);
                    ran = false;
                    Map<String, String> got;
                    try { got = live(g.getValue(), g.getKey(), way.sit, seed); }
                    catch (Exception x) { var c = x instanceof InvocationTargetException && x.getCause() != null ? x.getCause() : x; Watch.refused.merge(g.getKey() + way.sit.told() + ": " + c.getClass().getSimpleName() + " " + c.getMessage() + " " + (c.getStackTrace().length > 0 ? c.getStackTrace()[0] : ""), 1, Integer::sum); break; }
                    boolean did = ran;
                    if (!did && never(g.getKey()) == null) continue;
                    String sure = Watch.thrice(g.getKey(), got, () -> live(g.getValue(), g.getKey(), way.sit, seed));
                    if (sure == null || sure.contains("ran=?") || !answers.computeIfAbsent(g.getKey(), k -> new HashSet<>()).add(sure)) continue;
                    kept++;
                    if (did) woke.merge(g.getKey(), 1, Integer::sum);
                    Scene.question("goal/" + g.getKey().replace(' ', '~'), "seed=" + seed + way.sit.told() + (remembered.isEmpty() ? "" : " memory=" + String.join(",", remembered)) + (told.isEmpty() ? "" : " tell=" + String.join(",", told)), sure);
                }
                if (kept == 0) System.out.println("nothing new: " + g.getKey() + " in " + way);
            }
            System.out.println(place.getKey() + " again: " + Scene.questions + " questions, " + lives + " lives of " + took / Math.max(1, lives) / 1000 + " us");
        }
    }
    /** The few that come seldom, and only in one state. */
    static boolean goal(String goal, Sit sit) { return goal.contains("EatBlock") && sit.is.equals(Set.of("young")) || goal.contains("RandomStand") && sit.is.equals(Set.of("tame")); }
    static Scene first;
    /** The first scene is the one in which a goal's sleep is written down. */
    static Scene yardOf(Scene s) { if (first == null) first = s; return first; }
}
