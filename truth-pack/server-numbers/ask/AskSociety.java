import java.nio.file.Path;
import java.util.*;
import java.util.stream.*;
import net.minecraft.*;
import net.minecraft.core.*;
import net.minecraft.core.registries.*;
import net.minecraft.nbt.*;
import net.minecraft.network.chat.Component;
import net.minecraft.network.chat.numbers.*;
import net.minecraft.server.*;
import net.minecraft.server.level.*;
import net.minecraft.util.RandomSource;
import net.minecraft.world.*;
import net.minecraft.world.effect.*;
import net.minecraft.world.entity.*;
import net.minecraft.world.entity.ai.gossip.GossipType;
import net.minecraft.world.entity.ai.village.*;
import net.minecraft.world.entity.npc.*;
import net.minecraft.world.entity.raid.*;
import net.minecraft.world.item.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.scores.*;
import net.minecraft.world.scores.criteria.ObjectiveCriteria;

/** Raids, villagers and scoreboards: each method of theirs that is on the list, called on one made ready as the question's words say.
 *  `Q raid/<method> …`, `Q raid-wave/<who>~<wave> …`, `Q villager/<method> …`, `Q scoreboard/<method> …`, `Q scoreboard-criterion/<name> …`. */
final class AskSociety {
    static ServerLevel level;
    static BlockPos AT;
    static ServerPlayer hero;
    interface Do { Object now() throws Exception; }
    interface Ready { void now() throws Exception; }
    interface More { void say(Map<String, String> out) throws Exception; }
    static Object call(Class<?> of, Object on, String name, Object... with) throws Exception { return AskLevel.call(of, on, name, with); }

    /** One act on what `first` made; `of` is whose state is told, `more` says what else there is to see. */
    static void ask(String thing, String told, long seed, Ready first, Entity[] of, Do act, More more) throws Exception {
        String said = Watch.thrice(thing, () -> {
            try {
                AskCommands.hero = hero = (ServerPlayer) AskMobs.make(EntityType.PLAYER, seed, 0, 0);
                Vanilla.server.getPlayerList().getPlayers().add(hero);
                var data = (net.minecraft.world.level.storage.PrimaryLevelData) Vanilla.server.getWorldData(); data.setGameTime(1000); level.setDayTime(6000);
                first.now();
                Entity who = of[0] == null ? hero : of[0];
                AskMobs.dice(who, seed);
                var was = AskCommands.world();
                Watch.start(who);
                Object back = act.now();
                var out = Watch.seen(who, back instanceof BlockPos p ? Watch.rel(p) : back instanceof Double || back instanceof Float ? Watch.number(((Number) back).doubleValue()) : back);
                var now = AskCommands.world();
                now.forEach((k, v) -> { if (!v.equals(was.get(k))) out.put("world." + k, v); });
                for (String k : was.keySet()) if (!now.containsKey(k)) out.put("world." + k, "gone");
                if (more != null) more.say(out);
                AskCommands.sent(out);
                // The game keeps scores by hash, so who is told first means nothing.
                if (out.get("sent.set_score") instanceof String s) out.put("sent.set_score", Stream.of(s.split("\\+")).sorted().collect(Collectors.joining("+")));
                if (scoresOnly) out.keySet().removeIf(k -> !k.equals("answer") && !k.equals("heard") && !k.startsWith("world.score."));
                return out;
            } finally { of[0] = null; Vanilla.server.getPlayerList().getPlayers().clear(); AskCommands.undo(); AskCommands.hero = null; AskHolders.again(); raids().clear(); }
        });
        if (said != null) Scene.question(thing, "seed=" + seed + (told.isEmpty() ? "" : " " + told), said);
    }
    @SuppressWarnings("unchecked") static Map<Integer, Raid> raids() { return (Map<Integer, Raid>) Vanilla.get(Raids.class, level.getRaids(), "raidMap"); }

    // ---- raids ----

    static Raid raid;
    static Raid raid(int omen, int spawned, boolean started) {
        raid = new Raid(1, level, AT); raids().put(1, raid); raid.setRaidOmenLevel(omen);
        Vanilla.set(Raid.class, raid, "groupsSpawned", spawned); Vanilla.set(Raid.class, raid, "started", started);
        ((RandomSource) Vanilla.get(Raid.class, raid, "random")).setSeed(7);
        return raid;
    }
    static final More STATE = out -> {
        var tag = new CompoundTag(); raid.save(tag); Watch.flat("raid", tag, out);
        out.put("raid.alive", "" + raid.getTotalRaidersAlive()); out.put("raid.health", Watch.number(raid.getHealthOfLivingRaiders()) + "/" + Watch.number(raid.getTotalHealth()));
        var bar = (ServerBossEvent) Vanilla.get(Raid.class, raid, "raidEvent"); out.put("bar", Watch.said(bar.getName()) + "," + Watch.number(bar.getProgress()) + "," + bar.isVisible() + "," + bar.getPlayers().size());
    };
    static Raider raider(String kind, double x) { AskMobs.called = new UUID(8, (long) (x * 10) + kind.hashCode()); try { return (Raider) AskMobs.helper(EntityType.byString(kind).orElseThrow(), x, 0); } finally { AskMobs.called = null; } }
    static void village() { for (int n = 0; n < 6; n++) level.setBlock(AT.offset(n - 3, 0, 4), Blocks.RED_BED.defaultBlockState().setValue(BedBlock.PART, net.minecraft.world.level.block.state.properties.BedPart.HEAD), 3); for (int n = 0; n < 6; n++) { var p = AT.offset(n - 3, 0, 4); level.getPoiManager().take(h -> true, (h, q) -> q.equals(p), p, 1); } }
    static void raidsDo() throws Exception {
        Entity[] me = { null };
        Class<?> type = Class.forName("net.minecraft.world.entity.raid.Raid$RaiderType");
        for (Object t : (Object[]) Vanilla.get(type, null, "VALUES")) {
            String who = t.toString().toLowerCase(Locale.ROOT); int[] waves = (int[]) Vanilla.get(type, t, "spawnsPerWaveBeforeBonus");
            for (int n = 1; n < waves.length; n++) for (boolean bonus : new boolean[] { false, true }) for (var d : List.of(Difficulty.EASY, Difficulty.NORMAL, Difficulty.HARD)) { if (!bonus && d != Difficulty.EASY) continue; Vanilla.server.setDifficulty(d, true); var r = new Raid(1, level, AT); Scene.question("raid-wave/" + who + "~" + n, "difficulty=" + d.getKey() + " bonus=" + bonus, "come=" + call(Raid.class, r, "getDefaultNumSpawns", t, n, bonus)); }
            for (var d : List.of(Difficulty.EASY, Difficulty.NORMAL, Difficulty.HARD)) for (int n = 1; n < waves.length; n++) for (boolean bonus : new boolean[] { false, true }) { Vanilla.server.setDifficulty(d, true); var out = new ArrayList<String>(); for (int s = 0; s < 12; s++) out.add("" + call(Raid.class, new Raid(1, level, AT), "getPotentialBonusSpawns", t, RandomSource.create(Scene.seed(s)), n, new DifficultyInstance(d, 2_000_000, 3_600_000, 1), bonus)); Scene.question("raid-bonus/" + who, "difficulty=" + d.getKey() + " wave=" + n + " bonus=" + bonus + " seeds=0-11", "come=" + String.join(",", out)); }
        }
        Vanilla.server.setDifficulty(Difficulty.NORMAL, true);
        Scene.question("raid/getNumGroups", "difficulties=peaceful,easy,normal,hard", Arrays.stream(Difficulty.values()).map(d -> "" + new Raid(1, level, AT).getNumGroups(d)).collect(Collectors.joining(",", "waves=", "")));
        for (int omen = 0; omen <= 5; omen++) { var r = new Raid(1, level, AT); r.setRaidOmenLevel(omen); Scene.question("raid/getEnchantOdds", "omen=" + omen, "odds=" + Watch.number(r.getEnchantOdds()) + " most=" + r.getMaxRaidOmenLevel()); }
        for (int omen : new int[] { 0, 1, 4, 5 }) for (int have : new int[] { -1, 0, 3 }) ask("raid/absorbRaidOmen", "omen=" + omen + " effect=" + have, 1, () -> { raid(omen, 0, false); if (have >= 0) hero.addEffect(new MobEffectInstance(MobEffects.RAID_OMEN, 600, have)); }, me, () -> raid.absorbRaidOmen(hero), STATE);
        for (int s = 0; s < 4; s++) for (int far = 0; far < 3; far++) { int f = far; ask("raid/findRandomSpawnPos", "ring=" + far + " tries=20", Scene.seed(s), () -> raid(1, 0, false), me, () -> call(Raid.class, raid, "findRandomSpawnPos", f, 20), null); }
        for (boolean village : new boolean[] { true, false }) ask("raid/moveRaidCenterToNearbyVillageSection", "village=" + village, 1, () -> { if (village) village(); raid(1, 0, false); Vanilla.set(Raid.class, raid, "center", AT.offset(village ? 24 : 0, 0, 0)); }, me, () -> { call(Raid.class, raid, "moveRaidCenterToNearbyVillageSection"); return raid.getCenter(); }, null);
        for (int w = 0; w < 7; w++) for (int omen : new int[] { 1, 3 }) for (int s = 0; s < 2; s++) { int n = w; ask("raid/spawnGroup", "wave=" + (w + 1) + " omen=" + omen, Scene.seed(s), () -> raid(omen, n, true), me, () -> { call(Raid.class, raid, "spawnGroup", AT); return null; }, STATE); }
        for (String who : List.of("pillager", "ravager", "witch")) for (boolean old : new boolean[] { false, true }) ask("raid/joinRaid", "who=" + who + " wave=2 already-here=" + old, 1, () -> { raid(1, 2, true); me[0] = old ? raider(who, 2) : EntityType.byString(who).orElseThrow().create(level); if (!old) AskMobs.made.add(me[0]); }, me, () -> { raid.joinRaid(2, (Raider) me[0], AT, old); return null; }, STATE);
        for (int hurt : new int[] { 0, 10 }) for (boolean out : new boolean[] { false, true }) {
            Ready some = () -> { raid(1, 2, true); for (int n = 0; n < 2; n++) { var r = raider("pillager", 1 + n); raid.addWaveMob(2, r, true); if (n == 0) { me[0] = r; r.setHealth(24 - hurt); if (out) r.setPos(AT.getX() + 200, AT.getY(), AT.getZ()); } } raid.setLeader(2, (Raider) me[0]); };
            String told = "raiders=2 hurt=" + hurt + (out ? " strayed=200" : "");
            ask("raid/updateRaiders", told, 1, some, me, () -> { call(Raid.class, raid, "updateRaiders"); return null; }, STATE); ask("raid/updateBossbar", told, 1, some, me, () -> { raid.updateBossbar(); return null; }, STATE);
            for (boolean dead : new boolean[] { false, true }) ask("raid/removeFromRaid", told + " dead=" + dead, 1, some, me, () -> { raid.removeFromRaid((Raider) me[0], dead); return null; }, STATE);
        }
        ask("raid/addHeroOfTheVillage", "", 1, () -> raid(3, 0, false), me, () -> { raid.addHeroOfTheVillage(hero); return null; }, STATE); ask("raid/stop", "", 1, () -> { raid(3, 2, true); village(); }, me, () -> { raid.stop(); return raid.isStopped() + "," + raid.isOver(); }, STATE); ask("raid/save", "omen=3 waves=2", 1, () -> { raid(3, 2, true); raid.addHeroOfTheVillage(hero); }, me, () -> { var tag = new CompoundTag(); raid.save(tag); raid = new Raid(level, tag); return null; }, STATE);
        // From one tick to a whole wait between waves; in a village and where it is gone; and when all are beaten.
        for (int n : new int[] { 1, 20, 300, 301, 340 }) for (boolean village : new boolean[] { true, false }) ask("raid/tick", "times=" + n + " village=" + village + " omen=1", 1, () -> { if (village) village(); raid(1, 0, false); }, me, () -> { for (int i = 0; i < n; i++) raid.tick(); return null; }, STATE);
        for (int n : new int[] { 1, 41, 640 }) ask("raid/tick", "times=" + n + " village=true omen=1 beaten=1", 1, () -> { village(); raid(1, 6, true); raid.addHeroOfTheVillage(hero); }, me, () -> { for (int i = 0; i < n; i++) raid.tick(); return null; }, STATE);
        ask("raid/tick", "times=1 difficulty=peaceful", 1, () -> { village(); raid(1, 0, false); Vanilla.server.setDifficulty(Difficulty.PEACEFUL, true); }, me, () -> { raid.tick(); return null; }, STATE);
        for (boolean village : new boolean[] { true, false }) for (int omen : new int[] { 0, 4 }) ask("raid/Raids.createOrExtendRaid", "village=" + village + " effect=" + omen, 1, () -> { if (village) village(); hero.addEffect(new MobEffectInstance(MobEffects.RAID_OMEN, 600, omen)); raid = null; }, me, () -> { raid = level.getRaids().createOrExtendRaid(hero, AT); return raid == null ? "none" : raid.getCenter(); }, out -> { if (raid != null) STATE.say(out); });
        ask("raid/Raids.createOrExtendRaid", "village=true effect=1 raid=1", 1, () -> { village(); hero.addEffect(new MobEffectInstance(MobEffects.RAID_OMEN, 600, 1)); raid(1, 0, false); }, me, () -> { level.getRaids().createOrExtendRaid(hero, AT); return null; }, STATE);
        for (int far : new int[] { 10, 95, 96, 97, 200 }) ask("raid/Raids.getNearbyRaid", "far=" + far + " within=9216", 1, () -> raid(1, 0, false), me, () -> level.getRaids().getNearbyRaid(AT.offset(far, 0, 0), 9216) == null ? "none" : "one", null);
        for (String who : List.of("pillager", "ravager")) for (String how : List.of("well", "dead", "idle", "barred")) ask("raid/Raids.canJoinRaid", "who=" + who + " how=" + how, 1, () -> { raid(1, 0, false); me[0] = raider(who, 2); var r = (Raider) me[0]; if (how.equals("dead")) r.setHealth(0); if (how.equals("idle")) r.setNoActionTime(2500); if (how.equals("barred")) r.setCanJoinRaid(false); else r.setCanJoinRaid(true); }, me, () -> Raids.canJoinRaid((Raider) me[0], raid), null);
        for (String how : List.of("going", "stopped", "ruled-out")) ask("raid/Raids.tick", "how=" + how, 1, () -> { village(); raid(1, 0, false); if (how.equals("stopped")) raid.stop(); if (how.equals("ruled-out")) level.getGameRules().getRule(net.minecraft.world.level.GameRules.RULE_DISABLE_RAIDS).set(true, null); }, me, () -> { level.getRaids().tick(); return raids().size(); }, STATE);
    }

    // ---- villagers ----

    static Villager folk(double x, int stage) { AskMobs.called = new UUID(8, 100 + (long) x); try { var v = (Villager) AskMobs.make(EntityType.VILLAGER, 5, x, 0); v.setVillagerData(new VillagerData(VillagerType.PLAINS, VillagerProfession.FARMER, stage)); ((SimpleContainer) v.getInventory()).clearContent(); return v; } finally { AskMobs.called = null; } }
    static void villagers() throws Exception {
        Entity[] me = { null };
        for (var g : GossipType.values()) for (int n : new int[] { 5, 25, 100 }) ask("villager/getPlayerReputation", "gossip=" + g.getSerializedName() + ":" + n, 1, () -> { me[0] = folk(1, 1); ((Villager) me[0]).getGossips().add(hero.getUUID(), g, n); }, me, () -> ((Villager) me[0]).getPlayerReputation(hero), null);
        var events = new LinkedHashMap<String, ReputationEventType>(); events.put("zombie_villager_cured", ReputationEventType.ZOMBIE_VILLAGER_CURED); events.put("golem_killed", ReputationEventType.GOLEM_KILLED); events.put("villager_hurt", ReputationEventType.VILLAGER_HURT); events.put("villager_killed", ReputationEventType.VILLAGER_KILLED); events.put("trade", ReputationEventType.TRADE);
        for (var e : events.entrySet()) for (int times : new int[] { 1, 3 }) ask("villager/onReputationEventFrom", "event=" + e.getKey() + " times=" + times, 1, () -> me[0] = folk(1, 1), me, () -> { for (int n = 0; n < times; n++) ((Villager) me[0]).onReputationEventFrom(e.getValue(), hero); return ((Villager) me[0]).getPlayerReputation(hero); }, null);
        More offers = out -> { int n = 0; for (var o : ((Villager) me2[0]).getOffers()) out.put("offer." + n++, AskTrades.said(o) + "|used:" + o.getUses() + "|wanted:" + o.getDemand() + "|off:" + o.getSpecialPriceDiff() + "|asks:" + Watch.stack(o.getCostA())); };
        for (int hero_ : new int[] { -1, 0, 4 }) for (int rep : new int[] { 0, 20, 100, -100 }) ask("villager/updateSpecialPrices", "reputation=" + rep + " hero-of-the-village=" + hero_, 1, () -> { var v = folk(1, 2); me2[0] = me[0] = v; v.getOffers(); if (rep > 0) v.getGossips().add(hero.getUUID(), GossipType.TRADING, Math.min(25, rep)); if (rep == 100) v.getGossips().add(hero.getUUID(), GossipType.MAJOR_POSITIVE, 20); if (rep < 0) v.getGossips().add(hero.getUUID(), GossipType.MAJOR_NEGATIVE, 20); if (hero_ >= 0) hero.addEffect(new MobEffectInstance(MobEffects.HERO_OF_THE_VILLAGE, 600, hero_)); }, me, () -> { call(Villager.class, me[0], "updateSpecialPrices", hero); return null; }, offers);
        for (int xp : new int[] { 0, 8, 9, 249 }) for (int nth = 0; nth < 2; nth++) { int k = nth; ask("villager/rewardTradeXp", "xp=" + xp + " offer=" + nth, 3, () -> { var v = folk(1, xp > 100 ? 4 : 1); me2[0] = me[0] = v; v.setVillagerXp(xp); v.setTradingPlayer(hero); v.getOffers(); }, me, () -> { var v = (Villager) me[0]; call(Villager.class, v, "rewardTradeXp", v.getOffers().get(k)); return null; }, null); }
        for (int l = 1; l <= 4; l++) for (int s = 0; s < 3; s++) { int k = l; ask("villager/increaseMerchantCareer", "level=" + l, Scene.seed(s), () -> { me2[0] = me[0] = folk(1, k); ((Villager) me[0]).getOffers(); }, me, () -> { call(Villager.class, me[0], "increaseMerchantCareer"); return null; }, offers); }
        for (int used : new int[] { 0, 3, 16 }) for (int today : new int[] { 0, 1, 2 }) for (long since : new long[] { 100, 1201, 12001 }) for (String how : List.of("shouldRestock", "restock")) { if (how.equals("restock") && (today > 0 || since != 100)) continue; ask("villager/" + how, "used=" + used + (how.equals("restock") ? "" : " today=" + today + " since=" + since), 1, () -> { var v = folk(1, 1); me2[0] = me[0] = v; for (var o : v.getOffers()) for (int n = 0; n < used; n++) o.increaseUses(); Vanilla.set(Villager.class, v, "numberOfRestocksToday", today); Vanilla.set(Villager.class, v, "lastRestockGameTime", 20000 - since); Vanilla.set(Villager.class, v, "lastRestockCheckDayTime", 6000L); ((net.minecraft.world.level.storage.PrimaryLevelData) Vanilla.server.getWorldData()).setGameTime(20000); }, me, () -> { if (how.equals("restock")) { ((Villager) me[0]).restock(); return null; } return ((Villager) me[0]).shouldRestock(); }, offers); }
        for (String food : List.of("bread:3", "bread:2", "carrot:12", "potato:11", "beetroot:20", "wheat:9", "bread:1+carrot:20")) for (int full : new int[] { 0, 11, 12 }) {
            Ready fed = () -> { var v = folk(1, 1); me[0] = v; Vanilla.set(Villager.class, v, "foodLevel", full); for (String f : food.split("\\+")) { var i = AskLoot.item(f.split(":")[0]); i.setCount(Integer.parseInt(f.split(":")[1])); v.getInventory().addItem(i); } };
            ask("villager/eatAndDigestFood", "has=" + food + " fed=" + full, 1, fed, me, () -> { ((Villager) me[0]).eatAndDigestFood(); return null; }, null); ask("villager/canBreed", "has=" + food + " fed=" + full, 1, fed, me, () -> ((Villager) me[0]).canBreed(), null);
        }
        ask("villager/canBreed", "has=bread:3 fed=12 age=-100", 1, () -> { var v = folk(1, 1); me[0] = v; Vanilla.set(Villager.class, v, "foodLevel", 12); v.setAge(-100); }, me, () -> ((Villager) me[0]).canBreed(), null);
        // One kind at a time: the game keeps them by address, so which of two is passed on differs from one run to the next.
        for (var kind : GossipType.values()) for (int much : new int[] { 3, 20 }) for (long last : new long[] { 0, 5000 }) ask("villager/gossip", "other=" + kind.getSerializedName() + ":" + much + " last=" + last + " at=5100", 1, () -> { me[0] = folk(1, 1); var o = folk(2, 1); o.getGossips().add(hero.getUUID(), kind, much); Vanilla.set(Villager.class, me[0], "lastGossipTime", last); }, me, () -> { ((Villager) me[0]).gossip(level, (Villager) AskMobs.made.getLast(), 5100); return null; }, null);
        for (int n : new int[] { 1, 2, 3, 5 }) for (int s = 0; s < 2; s++) for (boolean slept : new boolean[] { true, false }) ask("villager/spawnGolemIfNeeded", "villagers=" + n + " want=3 slept=" + slept, Scene.seed(s), () -> { for (int i = 0; i < n; i++) { var v = folk(i, 1); if (i == 0) me[0] = v; if (slept) { v.getBrain().setMemory(net.minecraft.world.entity.ai.memory.MemoryModuleType.LAST_SLEPT, 900L); v.getBrain().setMemory(net.minecraft.world.entity.ai.memory.MemoryModuleType.LAST_WORKED_AT_POI, 900L); } } }, me, () -> { ((Villager) me[0]).spawnGolemIfNeeded(level, 1000, 3); return null; }, null);
        for (var job : BuiltInRegistries.VILLAGER_PROFESSION.holders().toList()) { String got = Watch.thrice("wants", () -> { try { var v = folk(1, 1); v.setVillagerData(new VillagerData(VillagerType.PLAINS, job.value(), 1)); return new TreeMap<>(Map.of("yes", BuiltInRegistries.ITEM.holders().filter(i -> v.wantsToPickUp(new ItemStack(i.value()))).map(i -> i.key().location().getPath()).sorted().collect(Collectors.joining(",")))); } finally { AskMobs.clean(); } }); Scene.question("villager/wantsToPickUp", "job=" + job.key().location().getPath() + " among=every-item", got); }
        for (String by : List.of("player", "zombie")) ask("villager/setLastHurtByMob", "by=" + by, 1, () -> me[0] = folk(1, 1), me, () -> { ((Villager) me[0]).setLastHurtByMob(by.equals("player") ? hero : (LivingEntity) AskMobs.helper(EntityType.ZOMBIE, 3, 0)); return ((Villager) me[0]).getPlayerReputation(hero); }, null);
    }
    static final Entity[] me2 = { null };

    // ---- scoreboards ----

    /** Set where a whole tick or a death of the player's is lived through for what it scores: what else those do is asked of players themselves. */
    static boolean scoresOnly;

    static ServerScoreboard board() { return Vanilla.server.getScoreboard(); }
    static Objective goal(String name, String by) { return board().addObjective(name, ObjectiveCriteria.byName(by).orElseThrow(), Component.literal("Shown"), ObjectiveCriteria.byName(by).orElseThrow().getDefaultRenderType(), false, null); }
    static void boards() throws Exception {
        Entity[] me = { null }; ScoreHolder a = ScoreHolder.forNameOnly("somebody");
        Ready one = () -> { var o = goal("points", "dummy"); goal("other", "dummy"); board().getOrCreatePlayerScore(hero, o).set(5); board().getOrCreatePlayerScore(a, o).set(7); board().getOrCreatePlayerScore(a, board().getObjective("other")).set(9); };
        Ready seen = () -> { one.now(); board().setDisplayObjective(DisplaySlot.SIDEBAR, board().getObjective("points")); };
        Ready teams = () -> { var t = board().addPlayerTeam("reds"); board().addPlayerTeam("blues"); board().addPlayerToTeam("somebody", t); };
        ask("scoreboard/addObjective", "name=points", 1, () -> {}, me, () -> { goal("points", "dummy"); return null; }, null); ask("scoreboard/addObjective", "name=points twice=1", 1, () -> goal("points", "dummy"), me, () -> { try { goal("points", "dummy"); return "again"; } catch (IllegalArgumentException e) { return "refused"; } }, null);
        for (var r : List.of(one, seen)) { String t = "shown=" + (r == seen); ask("scoreboard/removeObjective", t, 1, r::now, me, () -> { board().removeObjective(board().getObjective("points")); return null; }, null); ask("scoreboard/resetSinglePlayerScore", t, 1, r::now, me, () -> { board().resetSinglePlayerScore(a, board().getObjective("points")); return null; }, null); ask("scoreboard/resetAllPlayerScores", t, 1, r::now, me, () -> { board().resetAllPlayerScores(a); return null; }, null); ask("scoreboard/entityRemoved", t + " who=cow", 1, () -> { r.now(); var c = AskMobs.helper(EntityType.COW, 2, 0); board().getOrCreatePlayerScore(c, board().getObjective("points")).set(3); }, me, () -> { ((LivingEntity) AskMobs.made.getLast()).setHealth(0); board().entityRemoved(AskMobs.made.getLast()); return null; }, null); }
        ask("scoreboard/setDisplayObjective", "slot=sidebar", 1, one, me, () -> { board().setDisplayObjective(DisplaySlot.SIDEBAR, board().getObjective("points")); return null; }, null); ask("scoreboard/setDisplayObjective", "slot=sidebar other=1", 1, seen, me, () -> { board().setDisplayObjective(DisplaySlot.SIDEBAR, board().getObjective("other")); return null; }, null); ask("scoreboard/setDisplayObjective", "slot=sidebar none=1", 1, seen, me, () -> { board().setDisplayObjective(DisplaySlot.SIDEBAR, null); return null; }, null);
        for (var s : DisplaySlot.values()) ask("scoreboard-place/" + s.getSerializedName(), "", 1, one, me, () -> { board().setDisplayObjective(s, board().getObjective("points")); return s.id(); }, null);
        ask("scoreboard/addPlayerTeam", "", 1, () -> {}, me, () -> { board().addPlayerTeam("reds"); return null; }, null); ask("scoreboard/removePlayerTeam", "", 1, teams, me, () -> { board().removePlayerTeam(board().getPlayerTeam("reds")); return null; }, null);
        for (String t : List.of("reds", "blues")) ask("scoreboard/addPlayerToTeam", "who=somebody to=" + t + " from=reds", 1, teams, me, () -> board().addPlayerToTeam("somebody", board().getPlayerTeam(t)), null);
        for (String w : List.of("somebody", "nobody")) ask("scoreboard/removePlayerFromTeam", "who=" + w, 1, teams, me, () -> board().removePlayerFromTeam(w), null);
        ask("scoreboard/forAllObjectives", "by=dummy", 1, one, me, () -> { board().forAllObjectives(ObjectiveCriteria.DUMMY, a, s -> s.add(2)); return null; }, null);
        ask("scoreboard/savePlayerScores", "", 1, seen, me, () -> { var l = (ListTag) call(Scoreboard.class, board(), "savePlayerScores", Vanilla.registries); return l.stream().map(t -> { var m = new TreeMap<String, String>(); Watch.flat("", t, m); return m.toString().replace(" ", ""); }).sorted().collect(Collectors.joining("+")); }, null);
        ask("scoreboard/loadPlayerScores", "", 1, one, me, () -> { var l = (ListTag) call(Scoreboard.class, board(), "savePlayerScores", Vanilla.registries); board().resetAllPlayerScores(a); board().resetAllPlayerScores(hero); call(Scoreboard.class, board(), "loadPlayerScores", l, Vanilla.registries); return null; }, null);
        for (var f : new TreeMap<>(Map.of("blank", BlankFormat.INSTANCE, "fixed", new FixedFormat(Component.literal("much")), "styled", new StyledFormat(net.minecraft.network.chat.Style.EMPTY.withColor(ChatFormatting.RED)))).entrySet()) ask("scoreboard-number/" + f.getKey(), "", 1, seen, me, () -> { board().getObjective("points").setNumberFormat(f.getValue()); board().getOrCreatePlayerScore(a, board().getObjective("points")).numberFormatOverride(f.getValue()); return Watch.said(f.getValue().format(12)); }, null);
        // Each thing a score can count by itself, and what makes it count.
        scoresOnly = true;
        for (String by : ObjectiveCriteria.getCustomCriteriaNames().stream().sorted().toList()) {
            var c = ObjectiveCriteria.byName(by).orElseThrow();
            for (String act : List.of("tick", "hurt", "die", "kill", "level", "team-kill", "killed-by-team")) {
                String team = by.contains(".") ? by.substring(by.indexOf('.') + 1) : "red";
                if (by.contains(".") && !act.contains("team")) continue;
                ask("scoreboard-criterion/" + by, "act=" + act + " set-by-hand=" + !c.isReadOnly() + " drawn=" + c.getDefaultRenderType().getId(), 1, () -> {
                    goal("points", by); board().getOrCreatePlayerScore(hero, board().getObjective("points"), true).set(1);
                    var t = board().addPlayerTeam("them"); t.setColor(ChatFormatting.getByName(team)); var z = AskMobs.helper(EntityType.ZOMBIE, 2, 0); if (act.contains("team")) board().addPlayerToTeam(z.getScoreboardName(), t);
                }, me, () -> { var z = (LivingEntity) AskMobs.made.getLast(); switch (act) {
                    case "tick" -> hero.doTick(); case "hurt" -> { hero.setHealth(7); hero.getFoodData().setFoodLevel(9); hero.setAirSupply(50); hero.setItemSlot(EquipmentSlot.CHEST, AskLoot.item("diamond_chestplate")); hero.doTick(); hero.doTick(); }
                    case "die" -> hero.die(level.damageSources().fall()); case "level" -> { hero.giveExperiencePoints(100); hero.doTick(); }
                    case "kill" -> hero.awardKillScore(z, 1, level.damageSources().playerAttack(hero)); case "team-kill" -> hero.awardKillScore(z, 1, level.damageSources().playerAttack(hero)); default -> hero.die(level.damageSources().mobAttack(z)); } return null; }, null);
            }
        }
        // Who sees whose name, and who pushes whom.
        for (var v : Team.Visibility.values()) for (boolean same : new boolean[] { true, false }) for (boolean sees : new boolean[] { true, false }) ask("team-rule/visibility~" + v.name, "same=" + same + " sees-friends=" + sees, 1, () -> { var t = board().addPlayerTeam("reds"); t.setNameTagVisibility(v); t.setDeathMessageVisibility(v); t.setSeeFriendlyInvisibles(sees); board().addPlayerToTeam(hero.getScoreboardName(), t); AskMobs.called = new UUID(8, 1); var o = AskMobs.make(EntityType.PLAYER, 3, 2, 0); AskMobs.called = null; if (same) board().addPlayerToTeam("ear", t); hero.setInvisible(true); }, me, () -> { hero.die(level.damageSources().fall()); return "options:" + board().getPlayerTeam("reds").packOptions(); }, null);
        scoresOnly = false;
        for (var c : Team.CollisionRule.values()) for (String o : List.of("reds", "blues", "none")) ask("team-rule/collision~" + c.name, "other=" + o, 1, () -> { var t = board().addPlayerTeam("reds"); t.setCollisionRule(c); board().addPlayerTeam("blues"); var x = AskMobs.helper(EntityType.COW, 0.2, 0); me[0] = AskMobs.helper(EntityType.PIG, 0, 0); board().addPlayerToTeam(me[0].getScoreboardName(), t); if (!o.equals("none")) board().addPlayerToTeam(x.getScoreboardName(), board().getPlayerTeam(o)); }, me, () -> level.getEntities(me[0], me[0].getBoundingBox().inflate(1), EntitySelector.pushableBy(me[0])).stream().map(Watch::kind).sorted().collect(Collectors.joining(",", "pushes:", "")), null);
    }

    public static void main(String[] args) throws Exception {
        Vanilla.boot(Path.of(System.getProperty("java.io.tmpdir"), "world"));
        level = AskMobs.level = AskItems.level = AskSpawns.level = AskHolders.level = AskLevel.level = AskCommands.level = Scene.level; AT = Scene.MID;
        Scene.open("society", args[0]);
        Scene.flat(6, 10); Scene.lights = false;
        AskCommands.server = Vanilla.server; AskCommands.start();
        new Scene().fill(-6, -2, -6, 6, -1, 6, Blocks.STONE.defaultBlockState()).lay();
        AskCommands.undo();
        String part = System.getProperty("only", "");
        if (part.isEmpty() || part.equals("raids")) raidsDo();
        if (part.isEmpty() || part.equals("villagers")) villagers();
        if (part.isEmpty() || part.equals("boards")) boards();
        Watch.refused.forEach((k, n) -> System.out.println("vanilla cannot: " + n + "x " + k));
        System.out.println(Watch.unsteady + " values hang on dice no seed reaches");
        Scene.close("society");
        Runtime.getRuntime().halt(0);
    }
}
