import java.lang.reflect.*;
import java.nio.file.Path;
import java.util.*;
import java.util.stream.*;
import net.minecraft.core.*;
import net.minecraft.core.registries.*;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.protocol.game.*;
import net.minecraft.server.level.*;
import net.minecraft.server.players.SleepStatus;
import net.minecraft.world.*;
import net.minecraft.world.effect.*;
import net.minecraft.world.entity.*;
import net.minecraft.world.entity.projectile.*;
import net.minecraft.world.item.*;
import net.minecraft.world.level.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.levelgen.*;
import net.minecraft.world.level.material.Fluids;
import net.minecraft.world.level.storage.PrimaryLevelData;
import net.minecraft.world.phys.Vec3;

/** What the world does by itself, and what each game rule changes in it.
 *  `Q level-tick/<name> do=<what> seed=<n> …`: one call of that method of the level's, or of one of those that send mobs for it.
 *  `Q game-rule/<name> asked=what`: what it is to begin with, what a client is told as it is set to another value, and what of the words given to it it takes.
 *  `Q game-rule/<name> value=<v> do=<what> seed=<n>`: the same act under each value, on the same dice; the acts are the lines of `RULES` below. */
final class AskLevel {
    static ServerLevel level;
    static PrimaryLevelData data;
    static ServerPlayer hero;
    static BlockPos AT;

    interface Do { Object now() throws Exception; }
    interface Ready { void now() throws Exception; }
    static final Ready NONE = () -> {};
    static BlockState b(Block of) { return of.defaultBlockState(); }
    static void set(int x, int y, int z, BlockState s) { level.setBlock(AT.offset(x, y, z), s, Scene.QUIET); }
    static Object call(Class<?> of, Object on, String name, Object... with) throws Exception {
        for (Method m : of.getDeclaredMethods()) if (m.getName().equals(name) && m.getParameterCount() == with.length && !m.isBridge()) { m.setAccessible(true); try { return m.invoke(on, with); } catch (InvocationTargetException e) { throw e.getCause() instanceof Exception x ? x : e; } }
        throw new IllegalStateException(name);
    }

    /** As the world is between questions: noon, dry, and somebody in the middle. */
    static void calm() throws Exception {
        data.setGameTime(1000); data.setDayTime(6000); data.setClearWeatherTime(0); data.setRainTime(0); data.setThunderTime(0); data.setRaining(false); data.setThundering(false);
        level.setRainLevel(0); level.setThunderLevel(0); level.updateSkyBrightness();
        ((Collection<?>) Vanilla.get(ServerLevel.class, level, "blockEvents")).clear();
    }
    static Map<String, String> sky() {
        var out = new TreeMap<String, String>();
        out.put("time", "" + data.getDayTime()); out.put("age", "" + data.getGameTime());
        out.put("weather", "clear:" + data.getClearWeatherTime() + ",rain:" + data.getRainTime() + "," + data.isRaining() + ",thunder:" + data.getThunderTime() + "," + data.isThundering() + ",wet:" + Watch.number(level.getRainLevel(1)) + "," + Watch.number(level.getThunderLevel(1)));
        out.put("dim", "" + level.getSkyDarken());
        return out;
    }
    static Map<String, String> once(long seed, Ready first, Do act) throws Exception {
        try {
            calm();
            hero = (ServerPlayer) AskMobs.make(EntityType.PLAYER, seed, 0, 0);
            Vanilla.server.getPlayerList().getPlayers().add(hero);
            first.now();
            AskMobs.dice(hero, seed);
            var was = sky();
            Watch.start(hero);
            Object back = act.now();
            var out = Watch.seen(hero, back instanceof BlockPos p ? Watch.rel(p) : back instanceof ItemStack s ? Watch.stack(s) : back instanceof Double d ? Watch.number(d) : back);
            sky().forEach((k, v) -> { if (!v.equals(was.get(k))) out.put("world." + k, v); });
            AskCommands.sent(out);
            return out;
        } finally {
            Vanilla.server.getPlayerList().getPlayers().clear(); hero = null;
            AskHolders.again();
            calm();
        }
    }
    /** The first seed for which something comes of it; -1 when nothing does. */
    static long stirs(int tries, Ready first, Do act) throws Exception { for (int n = 0; n < tries; n++) if (!once(Scene.seed(n), first, act).isEmpty()) return Scene.seed(n); return -1; }
    static void tick(String name, String what, int tries, int keep, Ready first, Do act) throws Exception {
        var had = new HashSet<String>(); boolean came = false;
        for (int n = 0; n < tries && had.size() < keep; n++) {
            long seed = Scene.seed(n);
            var got = once(seed, first, act);
            if (had.contains(Watch.line(got))) continue;
            String said = Watch.thrice(name, got, () -> once(seed, first, act));
            if (said == null) return;
            had.add(said); had.add(Watch.line(got)); came |= !said.equals("nothing");
            Scene.question("level-tick/" + name, "do=" + what + " seed=" + seed, said);
        }
        if (!came) System.out.println("nothing came of " + name + " " + what);
    }

    // ---- the level's own ----

    static void ticks() throws Exception {
        for (int[] w : new int[][] { { 0, 0, 0, 0, 0 }, { 5, 0, 0, 0, 0 }, { 1, 1, 1, 1, 1 }, { 0, 1, 0, 100, 0 }, { 0, 1, 1, 1, 1 }, { 0, 100, 1, 1, 0 }, { 0, 100, 1, 100, 1 } })
            tick("advanceWeatherCycle", "clear:" + w[0] + ",rain:" + w[1] + "," + w[2] + ",thunder:" + w[3] + "," + w[4], 3, 3, () -> { data.setClearWeatherTime(w[0]); data.setRainTime(w[1]); data.setRaining(w[2] == 1); data.setThunderTime(w[3]); data.setThundering(w[4] == 1); }, () -> call(ServerLevel.class, level, "advanceWeatherCycle"));
        for (long at : new long[] { 0, 1000, 11999, 12542, 13000, 18000, 23459, 24000 + 6000, 24000 * 4 + 18000 }) {
            tick("tickTime", "from:" + at, 1, 1, () -> { data.setDayTime(at); level.updateSkyBrightness(); }, () -> call(ServerLevel.class, level, "tickTime"));
            for (int rain = 0; rain < 3; rain++) { int r = rain; tick("updateSkyBrightness", "at:" + at + ",rain:" + (r > 0 ? 1 : 0) + ",thunder:" + (r > 1 ? 1 : 0), 1, 1, () -> { level.setRainLevel(r > 0 ? 1 : 0); level.setThunderLevel(r > 1 ? 1 : 0); }, () -> { data.setDayTime(at); level.updateSkyBrightness(); return level.getSkyDarken(); }); }
        }
        // Whoever sleeps, of so many.
        for (int beds = 0; beds < 3; beds++) for (int more = 0; more < 3; more++) { int in = beds, out = more; for (String how : List.of("announceSleepStatus", "wakeUpAllPlayers")) tick(how, "asleep:" + in + ",awake:" + out, 1, 1, () -> people(in, out), () -> { call(ServerLevel.class, level, how); return how.startsWith("wake") ? level.players().stream().filter(LivingEntity::isSleeping).count() : null; }); }
        tick("findLightningTargetAround", "bare", 2, 2, NONE, () -> call(ServerLevel.class, level, "findLightningTargetAround", AT.offset(3, 5, 3)));
        tick("findLightningTargetAround", "rod", 2, 2, () -> level.setBlock(AT.offset(-4, 0, 4), b(Blocks.LIGHTNING_ROD), 3), () -> call(ServerLevel.class, level, "findLightningTargetAround", AT.offset(3, 5, 3)));
        tick("findLightningTargetAround", "cow", 2, 2, () -> AskMobs.helper(EntityType.COW, 4, 3), () -> call(ServerLevel.class, level, "findLightningTargetAround", AT.offset(3, 5, 3)));
        for (int i = 0; i < 2; i++) { int k = i; tick("runBlockEvents", k == 0 ? "note" : "gone", 1, 1, () -> { set(1, 0, 0, b(Blocks.NOTE_BLOCK)); level.blockEvent(AT.east(), Blocks.NOTE_BLOCK, 0, 0); if (k == 1) set(1, 0, 0, b(Blocks.STONE)); }, () -> call(ServerLevel.class, level, "runBlockEvents")); }
        tick("runBlockEvents", "piston", 1, 1, () -> { set(1, 0, 0, b(Blocks.PISTON).setValue(DirectionalBlock.FACING, Direction.EAST)); set(2, 0, 0, b(Blocks.OAK_LOG)); level.setBlock(AT.offset(1, 0, 1), b(Blocks.REDSTONE_BLOCK), 2); level.blockEvent(AT.east(), Blocks.PISTON, 0, 5); }, () -> call(ServerLevel.class, level, "runBlockEvents"));
        for (Block one : List.of(Blocks.SAND, Blocks.REPEATER, Blocks.STONE_BUTTON, Blocks.CACTUS, Blocks.FIRE, Blocks.STONE)) for (Block asked : List.of(one, Blocks.OAK_LEAVES)) tick("tickBlock", Scene.name(one) + ",asked:" + Scene.name(asked), 1, 1, () -> set(1, 1, 0, one == Blocks.STONE_BUTTON ? b(one).setValue(ButtonBlock.POWERED, true) : b(one)), () -> call(ServerLevel.class, level, "tickBlock", AT.offset(1, 1, 0), asked));
        for (var f : List.of(Fluids.WATER, Fluids.LAVA, Fluids.FLOWING_WATER, Fluids.FLOWING_LAVA)) for (Block there : List.of(Blocks.WATER, Blocks.LAVA)) for (int n : new int[] { 0, 3 }) tick("tickFluid", BuiltInRegistries.FLUID.getKey(f).getPath() + ",there:" + Scene.name(there) + ":" + n, 1, 1, () -> set(1, 0, 0, b(there).setValue(LiquidBlock.LEVEL, n)), () -> call(ServerLevel.class, level, "tickFluid", AT.offset(1, 0, 0), f));
        // Snow, ice and full cauldrons, by the land.
        for (String land : List.of("snowy_plains", "plains", "desert")) for (Block on : List.of(Blocks.STONE, Blocks.WATER, Blocks.CAULDRON, Blocks.SNOW)) for (boolean rain : new boolean[] { false, true })
            tick("tickPrecipitation", land + "," + Scene.name(on) + (rain ? ",rain" : ""), 4, 2, () -> { land(land); if (on == Blocks.WATER) set(2, -1, 0, b(on)); else if (on != Blocks.STONE) set(2, 0, 0, b(on)); if (rain) { data.setRaining(true); level.setRainLevel(1); } }, () -> { level.tickPrecipitation(AT.offset(2, 0, 0)); return null; });
        land("plains");
        for (int speed : new int[] { 0, 3, 200 }) for (boolean storm : new boolean[] { false, true })
            tick("tickChunk", "speed:" + speed + (storm ? ",storm" : ""), storm ? 60 : 3, 3, () -> { for (int x = -4; x < 5; x++) for (int z = -4; z < 5; z++) { set(x, -1, z, b(Blocks.FARMLAND).setValue(FarmBlock.MOISTURE, 7)); set(x, 0, z, b(Blocks.WHEAT)); } if (storm) { data.setRaining(true); data.setThundering(true); level.setRainLevel(1); level.setThunderLevel(1); land("snowy_plains"); } }, () -> { level.tickChunk(level.getChunkAt(AT), speed); return null; });
        land("plains");
        senders();
    }
    static void land(String name) { AskSpawns.biome(Vanilla.registries.registryOrThrow(Registries.BIOME).getHolderOrThrow(net.minecraft.resources.ResourceKey.create(Registries.BIOME, net.minecraft.resources.ResourceLocation.parse(name)))); }
    static void people(int asleep, int awake) throws Exception {
        level.removePlayerImmediately(hero, Entity.RemovalReason.DISCARDED); Vanilla.server.getPlayerList().getPlayers().clear();
        for (int n = 0; n < asleep + awake; n++) {
            AskMobs.called = new UUID(9, n);
            var p = (ServerPlayer) AskMobs.make(EntityType.PLAYER, 1 + n, n, 1); AskMobs.called = null;
            Vanilla.server.getPlayerList().getPlayers().add(p);
            if (n < asleep) { level.setBlock(AT.offset(n - 1, 0, 3), b(Blocks.RED_BED), 2); p.startSleeping(AT.offset(n - 1, 0, 3)); Vanilla.set(net.minecraft.world.entity.player.Player.class, p, "sleepCounter", 100); }
            if (n == 0) hero = p;
        }
        if (asleep + awake == 0) hero = (ServerPlayer) AskMobs.make(EntityType.PLAYER, 1, 0, 0);
        ((SleepStatus) Vanilla.get(ServerLevel.class, level, "sleepStatus")).update(level.players());
    }
    /** Those who send mobs now and then: their wait is over, somebody stands on the flat ground below, and it is their hour. */
    static void senders() throws Exception {
        var ground = new BlockPos(16, level.getHeight(Heightmap.Types.WORLD_SURFACE, 16, 16), 16);
        for (int x = -5; x <= 7; x++) for (int z = -5; z <= 7; z++) level.setChunkForced(x, z, true);
        for (int x = -5; x <= 7; x++) for (int z = -5; z <= 7; z++) level.getChunk(x, z);
        Ready below = () -> { hero.setPos(16.5, ground.getY(), 16.5); hero.awardStat(net.minecraft.stats.Stats.CUSTOM.get(net.minecraft.stats.Stats.TIME_SINCE_REST), 200000); data.setGameTime(24000L * 7); };
        tick("PhantomSpawner", "night", 40, 4, () -> { below.now(); data.setDayTime(18000); level.updateSkyBrightness(); }, () -> new PhantomSpawner().tick(level, true, true));
        tick("PhantomSpawner", "day", 4, 1, below, () -> new PhantomSpawner().tick(level, true, true));
        tick("PatrolSpawner", "day", 60, 4, () -> { below.now(); data.setDayTime(24000L * 6 + 1000); }, () -> new PatrolSpawner().tick(level, true, true));
        tick("PatrolSpawner", "early", 4, 1, () -> { below.now(); data.setDayTime(1000); }, () -> new PatrolSpawner().tick(level, true, true));
        tick("WanderingTraderSpawner", "due", 60, 4, () -> { below.now(); data.setWanderingTraderSpawnDelay(0); data.setWanderingTraderSpawnChance(75); }, () -> { var s = new net.minecraft.world.entity.npc.WanderingTraderSpawner(data); Vanilla.set(s.getClass(), s, "tickDelay", 1); ((net.minecraft.util.RandomSource) Vanilla.get(s.getClass(), s, "random")).setSeed(level.random.nextLong()); return s.tick(level, true, true) + "," + data.getWanderingTraderSpawnDelay() + "," + data.getWanderingTraderSpawnChance(); });
        // A village is beds that somebody could claim.
        Ready village = () -> { below.now(); for (int n = 0; n < 6; n++) level.setBlock(ground.offset(n * 2 - 6, 0, 5), b(Blocks.RED_BED).setValue(BedBlock.PART, net.minecraft.world.level.block.state.properties.BedPart.HEAD), 3); };
        Ready gone = () -> { for (int n = 0; n < 6; n++) level.setBlock(ground.offset(n * 2 - 6, 0, 5), b(Blocks.AIR), 3); };
        tick("CatSpawner", "village", 60, 4, village, () -> { try { return new net.minecraft.world.entity.npc.CatSpawner().tick(level, true, true); } finally { gone.now(); } });
        tick("CatSpawner", "wild", 3, 1, below, () -> new net.minecraft.world.entity.npc.CatSpawner().tick(level, true, true));
        tick("VillageSiege", "midnight", 60, 4, () -> { village.now(); data.setDayTime(18000); level.updateSkyBrightness(); }, () -> { try { var s = new net.minecraft.world.entity.ai.village.VillageSiege(); int came = 0; for (int n = 0; n < 6; n++) came += s.tick(level, true, true); return came + "," + Vanilla.get(s.getClass(), s, "siegeState"); } finally { gone.now(); } });
        tick("tickCustomSpawners", "all", 3, 1, below, () -> { level.tickCustomSpawners(true, true); return ((List<?>) Vanilla.get(ServerLevel.class, level, "customSpawners")).size(); });
        for (long c : level.getForcedChunks().toLongArray()) level.setChunkForced(ChunkPos.getX(c), ChunkPos.getZ(c), false);
    }

    // ---- rules ----

    record Act(String what, Ready first, Do act) {}
    static final Map<String, List<Act>> RULES = new TreeMap<>();
    static void rule(String names, String what, Ready first, Do act) { for (String n : names.split(" ")) RULES.computeIfAbsent(n, k -> new ArrayList<>()).add(new Act(what, first, act)); }
    static Mob mob; static Entity thing;
    static Mob make(EntityType<?> t, double x, double z) { return mob = (Mob) AskMobs.helper(t, x, z); }
    static void command(String c) { Vanilla.server.getCommands().performPrefixedCommand(hero.createCommandSourceStack().withPermission(4), c); }
    static void acts() {
        rule("doFireTick", "a fire by wood ticks", () -> { set(1, -1, 0, b(Blocks.OAK_PLANKS)); set(1, 0, 0, b(Blocks.FIRE)); }, () -> { level.getBlockState(AT.east()).tick(level, AT.east(), level.random); return null; });
        rule("mobGriefing", "a creeper bursts", () -> make(EntityType.CREEPER, 2, 0), () -> { call(net.minecraft.world.entity.monster.Creeper.class, mob, "explodeCreeper"); return null; });
        rule("mobGriefing", "a sheep eats grass", () -> { set(2, -1, 0, b(Blocks.GRASS_BLOCK)); make(EntityType.SHEEP, 2, 0); }, () -> { mob.setNoAi(false); var g = new net.minecraft.world.entity.ai.goal.EatBlockGoal(mob); g.start(); for (int n = 0; n < 40; n++) g.tick(); return null; });
        rule("keepInventory showDeathMessages", "somebody with things and levels dies", () -> { hero.getInventory().add(AskLoot.item("diamond")); hero.giveExperienceLevels(5); }, () -> { hero.die(level.damageSources().fall()); return null; });
        rule("doMobLoot doEntityDrops", "a sheep dies", () -> make(EntityType.SHEEP, 2, 0), () -> { mob.hurt(level.damageSources().playerAttack(hero), 100); return null; });
        rule("doEntityDrops doMobLoot", "a minecart breaks", () -> thing = AskMobs.make(EntityType.MINECART, 5, 2, 0), () -> thing.hurt(level.damageSources().playerAttack(hero), 100));
        rule("projectilesCanBreakBlocks", "an arrow hits a chorus flower", () -> { set(2, 0, 0, b(Blocks.CHORUS_FLOWER)); thing = AskMobs.make(EntityType.ARROW, 5, 1, 0); }, () -> { level.getBlockState(AT.offset(2, 0, 0)).onProjectileHit(level, level.getBlockState(AT.offset(2, 0, 0)), new net.minecraft.world.phys.BlockHitResult(Vec3.atCenterOf(AT.offset(2, 0, 0)), Direction.WEST, AT.offset(2, 0, 0), false), (Projectile) thing); return null; });
        rule("doTileDrops", "a stone is broken", NONE, () -> level.destroyBlock(AT.offset(1, -1, 0), true, hero));
        rule("commandBlockOutput", "a command block runs before an operator", () -> { set(1, 0, 0, b(Blocks.COMMAND_BLOCK)); Vanilla.server.getPlayerList().op(hero.getGameProfile()); }, () -> { try { var c = ((net.minecraft.world.level.block.entity.CommandBlockEntity) level.getBlockEntity(AT.east())).getCommandBlock(); c.setCommand("time set 5"); return c.performCommand(level) + "," + c.getSuccessCount(); } finally { Vanilla.server.getPlayerList().deop(hero.getGameProfile()); } });
        rule("naturalRegeneration", "eighty hungry ticks, well fed", () -> hero.setHealth(10), () -> { for (int n = 0; n < 80; n++) hero.getFoodData().tick(hero); return null; });
        rule("doDaylightCycle", "the time goes on", NONE, () -> call(ServerLevel.class, level, "tickTime"));
        rule("randomTickSpeed", "a chunk of ripening wheat ticks", () -> { for (int x = -4; x < 5; x++) for (int z = -4; z < 5; z++) { set(x, -1, z, b(Blocks.FARMLAND).setValue(FarmBlock.MOISTURE, 7)); set(x, 0, z, b(Blocks.WHEAT)); } }, () -> { level.tickChunk(level.getChunkAt(AT), level.getGameRules().getInt(GameRules.RULE_RANDOMTICKING)); return null; });
        rule("sendCommandFeedback logAdminCommands", "a command is run", NONE, () -> { command("time set 5"); return null; });
        rule("spectatorsGenerateChunks", "a spectator is passed over", () -> hero.setGameMode(GameType.SPECTATOR), () -> call(ChunkMap.class, level.getChunkSource().chunkMap, "skipPlayer", hero));
        rule("spawnRadius", "a newcomer's place is found", NONE, () -> hero.adjustSpawnLocation(level, new BlockPos(16, 200, 16)));
        rule("maxEntityCramming", "thirty in one place push", () -> { for (int n = 0; n < 30; n++) { AskMobs.called = new UUID(8, n); make(EntityType.CHICKEN, 0, 0); } AskMobs.called = null; make(EntityType.PIG, 0, 0); }, () -> { mob.getRandom().setSeed(level.random.nextLong()); call(LivingEntity.class, mob, "pushEntities"); return Watch.number(mob.getHealth()); });
        rule("doWeatherCycle", "the weather goes on", () -> data.setRainTime(1), () -> call(ServerLevel.class, level, "advanceWeatherCycle"));
        rule("doLimitedCrafting", "an unknown recipe is laid out", NONE, () -> new net.minecraft.world.inventory.ResultContainer().setRecipeUsed(level, hero, Vanilla.server.getRecipeManager().byKey(net.minecraft.resources.ResourceLocation.parse("bread")).orElseThrow()));
        rule("maxCommandChainLength", "a hundred commands in a row", NONE, () -> { AskCommands.functions().put(net.minecraft.resources.ResourceLocation.parse("asked:long"), net.minecraft.commands.functions.CommandFunction.fromLines(net.minecraft.resources.ResourceLocation.parse("asked:long"), Vanilla.server.getCommands().getDispatcher(), hero.createCommandSourceStack().withPermission(4), Collections.nCopies(100, "time add 1"))); command("function asked:long"); return null; });
        rule("maxCommandForkCount", "nine at once", () -> { for (int n = 0; n < 2; n++) { AskMobs.called = new UUID(8, n); make(EntityType.CHICKEN, n, 2); } AskMobs.called = null; }, () -> { command("execute as @e as @e run time add 1"); return null; });
        rule("commandModificationBlockLimit", "a fill of twenty-seven", NONE, () -> { command("fill ~-1 ~2 ~-1 ~1 ~4 ~1 stone"); return null; });
        rule("announceAdvancements", "something is achieved", NONE, () -> { var a = Vanilla.server.getAdvancements().get(net.minecraft.resources.ResourceLocation.parse("story/mine_stone")); try { return hero.getAdvancements().award(a, "get_stone"); } finally { hero.getAdvancements().revoke(a, "get_stone"); } });
        rule("disableRaids", "a raid is called", () -> hero.addEffect(new MobEffectInstance(MobEffects.RAID_OMEN, 100)), () -> level.getRaids().createOrExtendRaid(hero, AT) != null);
        rule("playersNetherPortalDefaultDelay", "how long a portal takes", NONE, () -> ((NetherPortalBlock) Blocks.NETHER_PORTAL).getPortalTransitionTime(level, hero));
        rule("playersNetherPortalCreativeDelay", "how long a portal takes a creative one", () -> hero.setGameMode(GameType.CREATIVE), () -> ((NetherPortalBlock) Blocks.NETHER_PORTAL).getPortalTransitionTime(level, hero));
        rule("drowningDamage fallDamage fireDamage freezeDamage", "who is proof against drowning, falling, fire, frost", NONE, () -> Stream.of(level.damageSources().drown(), level.damageSources().fall(), level.damageSources().onFire(), level.damageSources().freeze()).map(s -> "" + hero.isInvulnerableTo(s)).collect(Collectors.joining(",")));
        rule("doWardenSpawning", "a fourth warning", () -> { set(2, 0, 0, b(Blocks.SCULK_SHRIEKER).setValue(SculkShriekerBlock.CAN_SUMMON, true)); Vanilla.set(net.minecraft.world.level.block.entity.SculkShriekerBlockEntity.class, level.getBlockEntity(AT.offset(2, 0, 0)), "warningLevel", 4); }, () -> { ((net.minecraft.world.level.block.entity.SculkShriekerBlockEntity) level.getBlockEntity(AT.offset(2, 0, 0))).tryRespond(level); return null; });
        rule("forgiveDeadPlayers", "whom a piglin hates dies", () -> { make(EntityType.ZOMBIFIED_PIGLIN, 2, 0); var m = (NeutralMob) mob; m.setPersistentAngerTarget(hero.getUUID()); m.setRemainingPersistentAngerTime(200); }, () -> { ((NeutralMob) mob).playerDied(hero); return ((NeutralMob) mob).getRemainingPersistentAngerTime(); });
        rule("universalAnger", "an angry piglin meets a stranger", () -> { make(EntityType.ZOMBIFIED_PIGLIN, 2, 0); ((NeutralMob) mob).setPersistentAngerTarget(null); ((NeutralMob) mob).setRemainingPersistentAngerTime(200); }, () -> ((NeutralMob) mob).isAngryAt(hero));
        rule("playersSleepingPercentage", "how many of 1 to 10 must sleep", NONE, () -> IntStream.rangeClosed(1, 10).mapToObj(n -> { var s = new SleepStatus(); Vanilla.set(SleepStatus.class, s, "activePlayers", n); return "" + s.sleepersNeeded(level.getGameRules().getInt(GameRules.RULE_PLAYERS_SLEEPING_PERCENTAGE)); }).collect(Collectors.joining(",")));
        for (var by : List.of(Level.ExplosionInteraction.BLOCK, Level.ExplosionInteraction.MOB, Level.ExplosionInteraction.TNT)) rule("blockExplosionDropDecay mobExplosionDropDecay tntExplosionDropDecay", "a blast by " + by.getSerializedName(), () -> { hero.setPos(AT.getX() + 12, AT.getY(), AT.getZ()); for (int x = 0; x < 3; x++) for (int z = 0; z < 3; z++) set(x, 0, z, b(Blocks.DIRT)); }, () -> { level.explode(null, AT.getX() + 1.5, AT.getY() + 1.5, AT.getZ() + 1.5, 3, by); return null; });
        rule("snowAccumulationHeight", "it snows on snow", () -> { land("snowy_plains"); set(2, 0, 0, b(Blocks.SNOW)); data.setRaining(true); level.setRainLevel(1); }, () -> { for (int n = 0; n < 12; n++) level.tickPrecipitation(AT.offset(2, 0, 0)); return null; });
        for (Block f : List.of(Blocks.WATER, Blocks.LAVA)) rule("waterSourceConversion lavaSourceConversion", Scene.name(f) + " between two sources", () -> { set(1, 0, 0, b(f)); set(3, 0, 0, b(f)); set(2, 0, 0, b(f).setValue(LiquidBlock.LEVEL, 1)); }, () -> { level.getFluidState(AT.offset(2, 0, 0)).tick(level, AT.offset(2, 0, 0)); return null; });
        rule("globalSoundEvents", "a wither is born far off", NONE, () -> { level.globalLevelEvent(1023, AT.offset(300, 0, 0), 0); return null; });
        rule("doVinesSpread", "a vine ticks", () -> { for (int y = 0; y < 4; y++) for (int x = -1; x < 3; x++) set(x, y, 3, b(Blocks.STONE)); set(1, 2, 2, b(Blocks.VINE).setValue(VineBlock.SOUTH, true)); }, () -> { level.getBlockState(AT.offset(1, 2, 2)).randomTick(level, AT.offset(1, 2, 2), level.random); return null; });
        rule("enderPearlsVanishOnDeath", "a dead one's pearl flies on", () -> { thing = AskMobs.make(EntityType.ENDER_PEARL, 5, 2, 0); ((Projectile) thing).setOwner(hero); hero.setHealth(0); }, () -> { thing.tick(); return thing.isRemoved(); });
        rule("doInsomnia", "a night for phantoms", () -> { hero.awardStat(net.minecraft.stats.Stats.CUSTOM.get(net.minecraft.stats.Stats.TIME_SINCE_REST), 200000); data.setDayTime(18000); level.updateSkyBrightness(); }, () -> { int n = new PhantomSpawner().tick(level, true, true); return n == 0 ? null : n; });
        rule("doPatrolSpawning", "a day for a patrol", () -> { data.setDayTime(24000L * 6 + 1000); }, () -> { var s = new PatrolSpawner(); s.tick(level, true, true); return Vanilla.get(PatrolSpawner.class, s, "nextTick"); });
        rule("doTraderSpawning", "a trader is due", () -> { data.setWanderingTraderSpawnDelay(0); data.setWanderingTraderSpawnChance(25); }, () -> { var s = new net.minecraft.world.entity.npc.WanderingTraderSpawner(data); Vanilla.set(s.getClass(), s, "tickDelay", 1); ((net.minecraft.util.RandomSource) Vanilla.get(s.getClass(), s, "random")).setSeed(3); s.tick(level, true, true); return data.getWanderingTraderSpawnDelay() + "," + data.getWanderingTraderSpawnChance(); });
        rule("doMobSpawning", "a portal ticks", () -> { set(2, -1, 0, b(Blocks.OBSIDIAN)); set(2, 0, 0, b(Blocks.NETHER_PORTAL)); }, () -> { level.getBlockState(AT.offset(2, 0, 0)).randomTick(level, AT.offset(2, 0, 0), level.random); return null; });
        rule("disableElytraMovementCheck", "somebody glides eighteen blocks at once", () -> { hero.setItemSlot(EquipmentSlot.CHEST, AskLoot.item("elytra")); hero.startFallFlying(); hero.setPos(AT.getX() + 0.5, AT.getY() + 8, AT.getZ() + 0.5); hero.connection.resetPosition(); }, () -> { hero.connection.handleMovePlayer(new ServerboundMovePlayerPacket.Pos(AT.getX() + 18.5, AT.getY() + 8, AT.getZ() + 0.5, false)); return null; });
    }
    static void rules() throws Exception {
        acts();
        var kinds = new TreeMap<String, GameRules.Key<?>>();
        GameRules.visitGameRuleTypes(new GameRules.GameRuleTypeVisitor() { @Override public <T extends GameRules.Value<T>> void visit(GameRules.Key<T> k, GameRules.Type<T> t) { kinds.put(k.getId(), k); } });
        for (var e : kinds.entrySet()) {
            String name = e.getKey(); var key = e.getValue();
            String usual = new GameRules().getRule((GameRules.Key) key).serialize(); boolean yes = usual.equals("true") || usual.equals("false");
            var now = level.getGameRules().getRule((GameRules.Key) key); String was = now.serialize();
            // As the command sets it: what comes of each word, and what everybody is sent.
            String said = Watch.thrice(name, () -> { try { return once(1, NONE, () -> { var out = new ArrayList<String>(); for (String v : yes ? List.of("true", "false", "7") : List.of("0", "7", "-1", "33", "x")) { command("gamerule " + name + " " + v); out.add(v + ":" + ((GameRules.Value<?>) level.getGameRules().getRule((GameRules.Key) key)).serialize()); } return usual + "," + String.join(",", out); }); } finally { put(key, was); } });
            if (said != null) Scene.question("game-rule/" + name, "asked=what", said);
            for (Act a : RULES.getOrDefault(name, List.of())) {
                List<String> values = yes ? List.of("true", "false") : switch (name) { case "maxCommandChainLength" -> List.of("65536", "20", "0"); case "maxCommandForkCount" -> List.of("65536", "4"); case "commandModificationBlockLimit" -> List.of("32768", "27", "26"); case "playersSleepingPercentage" -> List.of("100", "50", "0", "1", "150"); case "maxEntityCramming" -> List.of("24", "0", "31", "5"); case "snowAccumulationHeight" -> List.of("1", "0", "4", "8"); case "randomTickSpeed" -> List.of("3", "0", "100"); default -> List.of(usual, "0", "5"); };
                try {
                    // A seed for which the value tells; else one for which something comes of it.
                    long seed = tells(name.equals("doMobSpawning") ? 6000 : 200, key, values, a);
                    for (String v : values) if (seed < 0) { put(key, v); seed = stirs(name.equals("doMobSpawning") ? 3000 : 60, a.first, a.act); }
                    if (seed < 0) { System.out.println("nothing came of " + name + ": " + a.what); continue; }
                    long s = seed; var all = new HashSet<String>();
                    for (String v : values) { put(key, v); String got = Watch.thrice(name, () -> once(s, a.first, a.act)); if (got == null) break; all.add(got); Scene.question("game-rule/" + name, "value=" + v + " seed=" + s + " do=" + a.what.replace(' ', '_'), got); }
                    if (all.size() < 2) System.out.println("no value tells: " + name + ": " + a.what);
                } catch (Throwable t) { System.out.println("vanilla cannot " + name + ": " + a.what + ": " + t); }
                finally { put(key, was); }
            }
            if (!RULES.containsKey(name)) System.out.println("no act for " + name);
        }
    }
    static long tells(int tries, GameRules.Key<?> key, List<String> values, Act a) throws Exception {
        for (int n = 0; n < tries; n++) {
            var said = new HashSet<Map<String, String>>();
            for (String v : values) { put(key, v); said.add(once(Scene.seed(n), a.first, a.act)); }
            if (said.size() > 1) return Scene.seed(n);
        }
        return -1;
    }
    static void put(GameRules.Key<?> k, String v) { call(k, v); }
    private static void call(GameRules.Key<?> k, String v) { var r = level.getGameRules().getRule((GameRules.Key) k); if (r instanceof GameRules.BooleanValue b) b.set(v.equals("true"), null); else ((GameRules.IntegerValue) r).set(Integer.parseInt(v), null); }

    public static void main(String[] args) throws Exception {
        Vanilla.boot(Path.of(System.getProperty("java.io.tmpdir"), "world"));
        level = AskMobs.level = AskItems.level = AskSpawns.level = AskHolders.level = Scene.level; AT = Scene.MID;
        AskCommands.level = level; AskCommands.server = Vanilla.server; AskCommands.ready();
        data = (PrimaryLevelData) Vanilla.server.getWorldData();
        Scene.open("level", args[0]);
        Scene.flat(6, 12);
        level.getGameRules().getRule(GameRules.RULE_DAYLIGHT).set(true, null); level.getGameRules().getRule(GameRules.RULE_WEATHER_CYCLE).set(true, null);
        for (var r : List.of(GameRules.RULE_DOMOBSPAWNING, GameRules.RULE_DO_PATROL_SPAWNING, GameRules.RULE_DO_TRADER_SPAWNING, GameRules.RULE_DOINSOMNIA)) level.getGameRules().getRule(r).set(true, null);
        Watch.deep = true;
        new Scene().fill(-6, -2, -6, 6, -1, 6, b(Blocks.STONE)).lay();
        String part = System.getProperty("only", "");
        if (!part.equals("rules")) ticks();
        if (!part.equals("ticks")) rules();
        Watch.refused.forEach((k, n) -> System.out.println("vanilla cannot: " + n + "x " + k));
        System.out.println(Watch.unsteady + " values hang on dice no seed reaches");
        Scene.close("level");
        Runtime.getRuntime().halt(0);
    }
}
