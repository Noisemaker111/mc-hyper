import java.lang.reflect.Method;
import java.nio.file.Path;
import java.util.*;
import java.util.stream.*;
import net.minecraft.core.*;
import net.minecraft.core.registries.*;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.resources.*;
import net.minecraft.server.level.*;
import net.minecraft.world.*;
import net.minecraft.world.damagesource.*;
import net.minecraft.world.effect.*;
import net.minecraft.world.entity.*;
import net.minecraft.world.entity.animal.Animal;
import net.minecraft.world.entity.item.ItemEntity;
import net.minecraft.world.entity.monster.RangedAttackMob;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.entity.projectile.*;
import net.minecraft.world.item.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.phys.*;

/** What every kind of thing that moves does, by each method the server calls on it: one is made in the middle of a scene, its dice are set, the method is
 *  called, and `Watch` tells what came of it. `Q entity-<method>/<kind> seed=<n> name=value …`, in the scene before it. */
final class AskMobs {
    static ServerLevel level;
    static String kind;
    static EntityType<?> type;

    public static void main(String[] args) throws Exception {
        Vanilla.boot(Path.of(System.getProperty("java.io.tmpdir"), "world"));
        level = Scene.level;
        Scene.open("mobs", args[0]);
        Watch.listen();
        var stone = Blocks.STONE.defaultBlockState();
        Map<String, Scene> scenes = new LinkedHashMap<>();
        scenes.put("ground", new Scene().fill(-5, -1, -5, 5, -1, 5, stone));
        scenes.put("water", new Scene().fill(-3, -1, -3, 3, -1, 3, stone).fill(-3, 0, -3, 3, 3, 3, Blocks.WATER.defaultBlockState()));
        scenes.put("lava", new Scene().fill(-3, -1, -3, 3, -1, 3, stone).fill(-3, 0, -3, 3, 2, 3, Blocks.LAVA.defaultBlockState()));
        scenes.put("air", new Scene().fill(-1, -5, -1, 1, -5, 1, stone));
        scenes.put("cave", new Scene().fill(-3, -1, -3, 3, -1, 3, stone).fill(-3, 4, -3, 3, 4, 3, stone).fill(-3, 0, -3, -3, 3, 3, stone).fill(3, 0, -3, 3, 3, 3, stone).fill(-3, 0, -3, 3, 3, -3, stone).fill(-3, 0, 3, 3, 3, 3, stone));
        for (var scene : scenes.entrySet()) {
            scene.getValue().lay();
            for (EntityType<?> t : BuiltInRegistries.ENTITY_TYPE) {
                type = t; kind = EntityType.getKey(t).getPath();
                switch (scene.getKey()) {
                    case "ground" -> onGround();
                    case "water", "lava", "air" -> move(scene.getKey());
                    default -> move("cave");
                }
            }
            System.out.println(scene.getKey() + ": " + Scene.questions + " questions");
        }
        Watch.refused.entrySet().stream().sorted((a, b) -> b.getValue() - a.getValue()).limit(60).forEach(e -> System.out.println("vanilla cannot: " + e.getValue() + "x " + e.getKey()));
        System.out.println(Watch.unsteady + " values hang on dice no seed reaches");
        Scene.close("mobs");
        Runtime.getRuntime().halt(0);
    }

    // ---- making one and calling it ----

    /** One of the kind in the middle, looking south, all it is born with by chance left as it fell and its dice then set. */
    static Entity make(EntityType<?> t, long seed, double x, double z) {
        Watch.dice(seed);
        Entity e = t == EntityType.PLAYER ? Watch.player("hero") : t.create(level);
        // Before it is added: the level goes by this name when it lets one in and when it lets it go.
        e.setUUID(called != null ? called : new UUID(7, seed ^ EntityType.getKey(t).hashCode()));
        e.moveTo(Watch.AT.x + x, Watch.AT.y, Watch.AT.z + z, 0, 0);
        e.setYHeadRot(0); e.setYBodyRot(0);
        if (e instanceof Mob m) m.setPersistenceRequired();
        settle(e);
        if (t != EntityType.PLAYER) level.addFreshEntity(e); else level.addNewPlayer((ServerPlayer) e);
        made.add(e);
        e.setOnGround(true);
        dice(e, seed);
        return e;
    }
    static void dice(Entity e, long seed) {
        ((net.minecraft.util.RandomSource) Vanilla.get(Entity.class, e, "random")).setSeed(seed);
        Watch.dice(seed);
        if (e instanceof LivingEntity l) shuffles(l.getBrain(), seed);
    }
    /** A brain that does one of several things draws which by dice of its own, one for each such choice, wherever in its behaviours that is kept. */
    static final Map<Class<?>, List<java.lang.reflect.Field>> inside = new HashMap<>();
    static void shuffles(net.minecraft.world.entity.ai.Brain<?> brain, long seed) {
        var seen = Collections.newSetFromMap(new IdentityHashMap<Object, Boolean>());
        var next = new ArrayDeque<Object>();
        next.add(Vanilla.get(net.minecraft.world.entity.ai.Brain.class, brain, "availableBehaviorsByPriority"));
        while (!next.isEmpty()) {
            Object o = next.poll();
            if (!seen.add(o)) continue;
            if (o instanceof Map<?, ?> m) { next.addAll(m.values()); continue; }
            if (o instanceof Iterable<?> all && !(o instanceof net.minecraft.world.entity.ai.behavior.ShufflingList<?>)) { for (Object x : all) if (x != null) next.add(x); continue; }
            if (!o.getClass().getName().startsWith("net.minecraft.world.entity.")) continue;
            if (o instanceof net.minecraft.world.entity.ai.behavior.ShufflingList<?>) ((net.minecraft.util.RandomSource) Vanilla.get(net.minecraft.world.entity.ai.behavior.ShufflingList.class, o, "random")).setSeed(seed);
            for (var f : inside.computeIfAbsent(o.getClass(), c -> {
                var out = new ArrayList<java.lang.reflect.Field>();
                for (Class<?> at = c; at != null && at != Object.class; at = at.getSuperclass()) for (var x : at.getDeclaredFields())
                    if (!x.getType().isPrimitive() && !java.lang.reflect.Modifier.isStatic(x.getModifiers()) && !Entity.class.isAssignableFrom(x.getType())) { x.setAccessible(true); out.add(x); }
                return out;
            })) try { Object x = f.get(o); if (x != null && !(x instanceof Entity) && !(x instanceof net.minecraft.world.entity.ai.Brain)) next.add(x); } catch (IllegalAccessException x) { throw new RuntimeException(x); }
        }
    }
    /** What a creature rolls for itself as it is made, by dice nobody can set: put where the roll begins. */
    static void settle(Entity e) {
        // A trader makes up its offers when it is first asked for them, and saving asks.
        if (e instanceof net.minecraft.world.entity.npc.AbstractVillager v) { v.getRandom().setSeed(7); v.getOffers(); }
        if (e instanceof net.minecraft.world.entity.animal.Chicken c) c.eggTime = 6000;
        if (e instanceof net.minecraft.world.entity.animal.armadillo.Armadillo) Vanilla.set(net.minecraft.world.entity.animal.armadillo.Armadillo.class, e, "scuteTime", 6000);
        if (e instanceof LivingEntity l) for (Object sense : ((Map<?, ?>) Vanilla.get(net.minecraft.world.entity.ai.Brain.class, l.getBrain(), "sensors")).values()) Vanilla.set(net.minecraft.world.entity.ai.sensing.Sensor.class, sense, "timeToTick", 1L);
    }
    /** All that was made since the last clearing: one that has gone where no chunk is loaded is found by nobody else, and the next of its name would be turned away. */
    static final List<Entity> made = new ArrayList<>();
    static void clean() { for (Entity e : made) if (!e.isRemoved()) { if (e instanceof ServerPlayer p) level.removePlayerImmediately(p, Entity.RemovalReason.DISCARDED); else e.discard(); } made.clear(); for (ServerPlayer p : List.copyOf(level.players())) level.removePlayerImmediately(p, Entity.RemovalReason.DISCARDED); Scene.putBack(); Scene.putBack(); Watch.count(); }

    static Method method(Class<?> c, String name, int takes) {
        Class<?> own = Vanilla.owner(c, Entity.class, name);
        if (own == null) return null;
        for (Class<?> at = c; at != null; at = at.getSuperclass()) for (Method m : at.getDeclaredMethods())
            if (m.getName().equals(name) && m.getParameterCount() == takes && !(name.equals("push") && takes == 1 && m.getParameterTypes()[0] != Entity.class) && !(name.equals("performRangedAttack") && m.getParameterTypes()[0] != LivingEntity.class) && !m.isBridge() && !m.isSynthetic()) { m.setAccessible(true); return m; }
        return null;
    }
    interface Setup { Object[] of(Entity e) throws Exception; }
    static Class<?> cls;
    /** Asks a method in one way: `setup` readies the creature and gives what the method is handed. */
    static void ask(String name, int takes, String told, Setup setup) throws Exception { ask(name, takes, told, 1, setup); }
    static void ask(String name, int takes, String told, int seeds, Setup setup) throws Exception {
        Method m = method(cls, name, takes);
        if (m == null) return;
        var given = new HashSet<String>();
        for (int n = 0, kept = 0; n < (seeds > 1 ? 24 : 1) && kept < seeds; n++) {
            long seed = Scene.seed(n);
            String said = Watch.thrice(name, () -> {
                try {
                    Entity e = make(type, seed, 0, 0);
                    Object[] with = setup.of(e);
                    dice(e, seed);
                    Watch.start(e);
                    Object back = m.invoke(e, with);
                    if (back instanceof net.minecraft.sounds.SoundEvent s) back = Watch.sound(s);
                    Map<String, String> other = Map.of();
                    if (back instanceof Entity b) { back = Watch.kind(b); if (b != e) { settle(b); other = Watch.state(b); } }
                    if (back == null && m.getReturnType() == net.minecraft.sounds.SoundEvent.class) back = "none";
                    if (back instanceof SpawnGroupData) back = "group";
                    var seen = Watch.seen(e, back);
                    other.forEach((k, v) -> seen.put("new." + k, v));
                    // One gene in 32 is another than its parents', by the cub's own dice.
                    if (kind.equals("panda") && !other.isEmpty()) for (String k : List.of("HiddenGene", "MainGene", "told.20", "told.21")) seen.put("new." + k, "?");
                    return seen;
                } finally { clean(); }
            });
            // One with no strength to hit with cannot: vanilla falls over when it is told to.
            if (said == null && name.equals("doHurtTarget")) said = "cannot";
            if (said == null) return;
            if (n > 0 && !given.add(said)) continue;
            given.add(said); kept++;
            Scene.question("entity-" + name + "/" + kind, "seed=" + seed + (told.isEmpty() ? "" : " " + told), said);
        }
    }
    /** What a method says to each of many things, in one answer. */
    interface Each<T> { Object of(Entity e, T t) throws Exception; }
    static <T> void list(String name, int takes, String told, Collection<T> of, java.util.function.Function<T, String> named, Each<T> each) throws Exception {
        Method m = method(cls, name, takes);
        if (m == null) return;
        String said = Watch.thrice(name, () -> {
            try {
                Entity e = make(type, 1, 0, 0);
                var yes = new ArrayList<String>();
                for (T t : of) if (Boolean.TRUE.equals(m.invoke(e, each.of(e, t)))) yes.add(named.apply(t));
                return new TreeMap<>(Map.of("yes", yes.isEmpty() ? "none" : String.join(",", yes)));
            } finally { clean(); }
        });
        if (said != null) Scene.question("entity-" + name + "/" + kind, told, said);
    }

    // ---- the ways of asking ----

    static final List<String> HARM = List.of("generic", "player_attack", "mob_attack", "arrow", "on_fire", "in_fire", "lava", "fall", "drown", "magic", "indirect_magic", "explosion", "cactus", "freeze", "lightning_bolt", "wither", "starve", "sonic_boom", "out_of_world", "hot_floor", "sweet_berry_bush", "thorns", "fly_into_wall", "falling_anvil", "generic_kill");
    static Holder<DamageType> harm(String s) { return Vanilla.registries.registryOrThrow(Registries.DAMAGE_TYPE).getHolderOrThrow(ResourceKey.create(Registries.DAMAGE_TYPE, ResourceLocation.withDefaultNamespace(s))); }
    static DamageSource source(String s) {
        return switch (s) {
            case "player_attack" -> new DamageSource(harm(s), helper(EntityType.PLAYER, 2, 0));
            case "mob_attack", "thorns" -> new DamageSource(harm(s), helper(EntityType.ZOMBIE, 2, 0));
            case "arrow" -> { Entity by = helper(EntityType.SKELETON, 3, 0); Entity shot = helper(EntityType.ARROW, 1, 0); ((Projectile) shot).setOwner(by); yield new DamageSource(harm(s), shot, by); }
            default -> new DamageSource(harm(s));
        };
    }
    /** What the next one made is called, where the kind and the seed do not tell it from another. */
    static UUID called;
    /** Somebody else in the scene: still, silent and of no interest to anybody. */
    static Entity helper(EntityType<?> t, double x, double z) {
        Entity e = make(t, 5, x, z);
        if (e instanceof Mob m) { m.setNoAi(true); }
        e.setSilent(true);
        return e;
    }
    static ItemStack item(String s) { return AskLoot.item(s); }
    static final Map<EquipmentSlot, String> ARMOUR = Map.of(EquipmentSlot.HEAD, "iron_helmet", EquipmentSlot.CHEST, "diamond_chestplate+protection:4", EquipmentSlot.LEGS, "iron_leggings", EquipmentSlot.FEET, "golden_boots+feather_falling:4");
    static void dress(Entity e) { if (e instanceof LivingEntity l) { ARMOUR.forEach((s, i) -> l.setItemSlot(s, item(i))); worn(l); } }
    static void worn(LivingEntity l) { try { Method m = LivingEntity.class.getDeclaredMethod("detectEquipmentUpdates"); m.setAccessible(true); m.invoke(l); } catch (ReflectiveOperationException x) { throw new RuntimeException(x); } }
    static final List<String> HANDS = List.of("", "wheat", "carrot", "apple", "golden_apple", "golden_carrot", "beetroot_seeds", "bone", "beef", "cod", "tropical_fish_bucket", "sweet_berries", "bamboo", "seagrass", "slime_ball", "crimson_fungus", "warped_fungus", "cactus", "torchflower_seeds", "hay_block", "spider_eye", "dandelion", "sugar",
        "saddle", "lead", "shears", "bucket", "water_bucket", "milk_bucket", "bowl", "red_dye", "flint_and_steel", "gold_ingot", "iron_ingot", "brush", "honeycomb", "diamond_horse_armor", "wolf_armor", "white_carpet", "chest", "emerald", "stick", "iron_axe", "diamond_sword");

    static void onGround() throws Exception {
        Entity one = make(type, 1, 0, 0);
        cls = one.getClass();
        String is = "width=" + Watch.number(type.getWidth()) + " height=" + Watch.number(type.getHeight()) + " eyes=" + Watch.number(one.getEyeHeight()) + " group=" + type.getCategory().getName() + " fireproof=" + type.fireImmune()
            + " seen-from=" + type.clientTrackingRange() + " told-every=" + type.updateInterval() + " tells-speed=" + type.trackDeltas() + " saved=" + type.canSerialize() + " summoned=" + type.canSummon() + " spawns-far=" + type.canSpawnFarFromPlayer()
            + " pushable=" + one.isPushable() + " hit=" + one.isPickable() + " solid=" + one.canBeCollidedWith() + " step=" + Watch.number(one.maxUpStep())
            + (one instanceof LivingEntity l ? " health=" + Watch.number(l.getMaxHealth()) + " undead=" + type.is(net.minecraft.tags.EntityTypeTags.UNDEAD) + " drowns=" + !l.canBreatheUnderwater() : "");
        Scene.question("entity/" + kind, "", is);
        clean();

        move("ground");
        for (String s : HARM) for (float much : new float[] { 1, 5, 1000 }) if (much == 5 || List.of("generic", "player_attack", "on_fire", "fall").contains(s)) ask("hurt", 2, "by=" + s + " much=" + (int) much, e -> new Object[] { source(s), much });
        for (String s : List.of("generic", "player_attack", "arrow", "fall", "magic", "in_fire")) ask("hurt", 2, "by=" + s + " much=5 armour=1", e -> { dress(e); return new Object[] { source(s), 5f }; });
        ask("hurt", 2, "by=player_attack much=5 safe=20", e -> { e.invulnerableTime = 20; if (e instanceof LivingEntity) Vanilla.set(LivingEntity.class, e, "lastHurt", 3f); return new Object[] { source("player_attack"), 5f }; });
        for (String s : List.of("generic", "player_attack", "magic", "fall", "out_of_world")) {
            ask("actuallyHurt", 2, "by=" + s + " much=6", e -> new Object[] { source(s), 6f });
            ask("actuallyHurt", 2, "by=" + s + " much=6 armour=1", e -> { dress(e); return new Object[] { source(s), 6f }; });
            ask("actuallyHurt", 2, "by=" + s + " much=6 effect=resistance:1", e -> { ((LivingEntity) e).addEffect(new MobEffectInstance(MobEffects.DAMAGE_RESISTANCE, 200, 1)); return new Object[] { source(s), 6f }; });
            ask("actuallyHurt", 2, "by=" + s + " much=6 absorption=4", e -> { ((LivingEntity) e).getAttribute(net.minecraft.world.entity.ai.attributes.Attributes.MAX_ABSORPTION).setBaseValue(4); ((LivingEntity) e).setAbsorptionAmount(4); return new Object[] { source(s), 6f }; });
        }
        for (String s : List.of("generic", "player_attack", "arrow", "lightning_bolt", "on_fire")) {
            ask("die", 1, "by=" + s, 3, e -> new Object[] { source(s) });
            ask("dropAllDeathLoot", 2, "by=" + s, 4, e -> { hunted(e, s); return new Object[] { level, source(s) }; });
            if (s.equals("generic") || s.equals("player_attack")) ask("dropCustomDeathLoot", 3, "by=" + s + " hunted=1", 3, e -> { hunted(e, s); if (e instanceof Mob m) { m.setItemSlot(EquipmentSlot.MAINHAND, item("iron_sword")); m.setItemSlot(EquipmentSlot.HEAD, item("golden_helmet")); m.setDropChance(EquipmentSlot.MAINHAND, 0.5f); m.setDropChance(EquipmentSlot.HEAD, 2f); } return new Object[] { level, source(s), true }; });
        }
        for (var t : List.of(EntityType.ZOMBIE, EntityType.PLAYER, EntityType.IRON_GOLEM)) for (String held : List.of("", "diamond_sword+sharpness:3+fire_aspect:1"))
            ask("doHurtTarget", 1, "whom=" + EntityType.getKey(t).getPath() + (held.isEmpty() ? "" : " held=" + held), 2, e -> { if (e instanceof LivingEntity l) l.setItemSlot(EquipmentSlot.MAINHAND, item(held)); Entity whom = helper(t, 0, 1); target = whom; return new Object[] { whom }; });
        for (var way : Map.of("mobInteract", 2, "interact", 2, "interactAt", 3).entrySet()) {
            Method m = method(cls, way.getKey(), way.getValue());
            if (m == null) continue;
            var does = new ArrayList<String>();
            for (String held : HANDS) {
                Setup by = e -> { var p = (Player) helper(EntityType.PLAYER, 0, 2); p.setItemInHand(InteractionHand.MAIN_HAND, item(held)); target = p; return way.getValue() == 3 ? new Object[] { p, new Vec3(0, 1.5, 0), InteractionHand.MAIN_HAND } : new Object[] { p, InteractionHand.MAIN_HAND }; };
                boolean[] idle = { true };
                try { Entity e = make(type, 1, 0, 0); Object[] with = by.of(e); dice(e, 1); Watch.start(e); Object back = m.invoke(e, with); idle[0] = back == InteractionResult.PASS && Watch.seen(e, null).isEmpty(); } catch (java.lang.reflect.InvocationTargetException x) { idle[0] = false; } finally { clean(); }
                if (idle[0]) continue;
                does.add(held.isEmpty() ? "nothing" : held);
                ask(way.getKey(), way.getValue(), held.isEmpty() ? "" : "held=" + held, way.getKey().equals("mobInteract") ? 2 : 1, by);
            }
            // Of all that a hand could hold, what it takes any notice of.
            Scene.question("entity-" + way.getKey() + "/" + kind, "among=" + String.join(",", HANDS).replaceFirst("^", "nothing"), "yes=" + (does.isEmpty() ? "none" : String.join(",", does)));
        }
        ask("mobInteract", 2, "held=name_tag", e -> { var p = (Player) helper(EntityType.PLAYER, 0, 2); var tag = item("name_tag"); tag.set(net.minecraft.core.component.DataComponents.CUSTOM_NAME, net.minecraft.network.chat.Component.literal("Bob")); p.setItemInHand(InteractionHand.MAIN_HAND, tag); target = p; return new Object[] { p, InteractionHand.MAIN_HAND }; });
        for (var why : List.of(MobSpawnType.NATURAL, MobSpawnType.SPAWN_EGG, MobSpawnType.STRUCTURE, MobSpawnType.SPAWNER))
            ask("finalizeSpawn", 4, "why=" + why.name().toLowerCase(Locale.ROOT), why == MobSpawnType.NATURAL ? 6 : 1, e -> new Object[] { level, new DifficultyInstance(Difficulty.HARD, 2_000_000, 3_600_000, 1f), why, null });
        ask("populateDefaultEquipmentSlots", 2, "difficulty=hard", 6, e -> new Object[] { Vanilla.get(Entity.class, e, "random"), new DifficultyInstance(Difficulty.HARD, 2_000_000, 3_600_000, 1f) });
        ask("populateDefaultEquipmentSlots", 2, "difficulty=easy", 2, e -> new Object[] { Vanilla.get(Entity.class, e, "random"), new DifficultyInstance(Difficulty.EASY, 0, 0, 0f) });
        for (float far : new float[] { 2, 3, 4, 7.5f, 30 }) {
            ask("causeFallDamage", 3, "far=" + Watch.number(far), e -> new Object[] { far, 1f, source("fall") });
            ask("checkFallDamage", 4, "far=" + Watch.number(far) + " landed=1", e -> { e.fallDistance = far; return new Object[] { -0.5, true, level.getBlockState(Scene.MID.below()), Scene.MID.below() }; });
        }
        ask("causeFallDamage", 3, "far=10 armour=1", e -> { dress(e); return new Object[] { 10f, 1f, source("fall") }; });
        ask("checkFallDamage", 4, "far=1 landed=0 down=-0.5", e -> { e.fallDistance = 1; return new Object[] { -0.5, false, Blocks.AIR.defaultBlockState(), Scene.MID.below() }; });
        ask("thunderHit", 2, "", 2, e -> { var bolt = EntityType.LIGHTNING_BOLT.create(level); bolt.moveTo(Watch.AT); return new Object[] { level, bolt }; });
        ask("playerTouch", 1, "", e -> { var p = helper(EntityType.PLAYER, 0, 0); target = p; if (e instanceof ItemEntity i) { i.setItem(item("diamond")); i.setNoPickUpDelay(); } return new Object[] { p }; });
        for (var t : List.of(EntityType.PLAYER, EntityType.ZOMBIE)) ask("performRangedAttack", 2, "whom=" + EntityType.getKey(t).getPath(), 2, e -> { if (e instanceof net.minecraft.world.entity.monster.AbstractSkeleton || e instanceof net.minecraft.world.entity.monster.Illusioner) ((LivingEntity) e).setItemSlot(EquipmentSlot.MAINHAND, item("bow")); return new Object[] { helper(t, 0, 8), 1f }; });
        list("canBeAffected", 1, "", BuiltInRegistries.MOB_EFFECT.holders().toList(), h -> h.key().location().getPath(), (e, h) -> new MobEffectInstance(h, 100));
        list("isInvulnerableTo", 1, "", Vanilla.registries.registryOrThrow(Registries.DAMAGE_TYPE).holders().sorted(Comparator.comparing(h -> h.key().location().toString())).toList(), h -> h.key().location().getPath(), (e, h) -> new DamageSource(h));
        list("isFood", 1, "", BuiltInRegistries.ITEM.stream().filter(i -> i != Items.AIR).toList(), i -> BuiltInRegistries.ITEM.getKey(i).getPath(), (e, i) -> new ItemStack(i));
        ask("getBreedOffspring", 2, "", 3, e -> { var other = type.create(level); other.moveTo(Watch.AT.x + 1, Watch.AT.y, Watch.AT.z); dice(other, 9); for (Entity each : List.of(e, other)) if (each instanceof net.minecraft.world.entity.animal.horse.Llama) try { Method m = net.minecraft.world.entity.animal.horse.Llama.class.getDeclaredMethod("setStrength", int.class); m.setAccessible(true); m.invoke(each, 3); } catch (ReflectiveOperationException x) { throw new RuntimeException(x); } return new Object[] { level, other }; });
        for (double far : new double[] { 31, 33, 129 }) ask("removeWhenFarAway", 1, "far=" + (int) far, e -> new Object[] { far * far });
        for (var t : List.of(EntityType.ZOMBIE, EntityType.COW)) ask("push", 1, "by=" + EntityType.getKey(t).getPath(), e -> { target = helper(t, 0.3, 0.1); return new Object[] { target }; });
        ask("push", 3, "x=0.5 y=0.25 z=-0.5", e -> new Object[] { 0.5, 0.25, -0.5 });
        for (var why : List.of(Entity.RemovalReason.KILLED, Entity.RemovalReason.DISCARDED)) ask("remove", 1, "why=" + why.name().toLowerCase(Locale.ROOT), 2, e -> new Object[] { why });
        ask("positionRider", 2, "who=player", e -> { target = helper(EntityType.PLAYER, 0, 0); target.startRiding(e, true); target.setPos(Watch.AT.x + 9, Watch.AT.y, Watch.AT.z); return new Object[] { target, (Entity.MoveFunction) Entity::setPos }; });
        for (var into : List.of(EntityType.ZOMBIE, EntityType.DROWNED)) ask("convertTo", 2, "into=" + EntityType.getKey(into).getPath() + " keeps=1", e -> { dress(e); e.setCustomName(net.minecraft.network.chat.Component.literal("Bob")); return new Object[] { into, true }; });
        ask("getAmbientSound", 0, "", 2, e -> new Object[0]);
        for (String s : List.of("generic", "on_fire", "drown", "freeze", "sweet_berry_bush", "thorns")) ask("getHurtSound", 1, "by=" + s, e -> new Object[] { source(s) });
        ask("getDeathSound", 0, "", e -> new Object[0]);
        ask("getExperienceReward", 2, "", 3, e -> { ((LivingEntity) e).setLastHurtByPlayer((Player) helper(EntityType.PLAYER, 0, 2)); return new Object[] { level, null }; });
        ask("getExperienceReward", 2, "hunted=0", e -> new Object[] { level, null });
        ask("getBaseExperienceReward", 0, "", 3, e -> new Object[0]);
        ask("getBaseExperienceReward", 0, "armour=1", 2, e -> { dress(e); return new Object[0]; });
        ask("rideTick", 0, "on=boat", e -> { target = helper(EntityType.BOAT, 0, 0); e.startRiding(target, true); return new Object[0]; });
        saves();
        hits();
        // What a client is told to show: on the server only the few that change something of the creature itself.
        for (int n = 0; n < 71; n++) { byte b = (byte) n; if (n == 3 || n == 2 || n == 10 || n == 35 || n == 60) ask("handleEntityEvent", 1, "event=" + n, e -> new Object[] { b }); }
    }
    static Entity target;
    static void hunted(Entity e, String by) { if (e instanceof LivingEntity l && by.equals("player_attack")) l.setLastHurtByPlayer((Player) helper(EntityType.PLAYER, 0, 2)); }

    /** What is written of it, and what is written after it has read what another was. */
    static void saves() throws Exception {
        for (String m : List.of("addAdditionalSaveData", "readAdditionalSaveData")) {
            Method way = method(cls, m, 1);
            if (way == null) continue;
            for (int n = 0; n < 3; n++) {
                int seed = n;
                String said = Watch.thrice(m, () -> {
                    try {
                        Entity e = make(type, Scene.seed(seed), 0, 0);
                        if (e instanceof Mob mob && seed > 0) mob.finalizeSpawn(level, new DifficultyInstance(Difficulty.HARD, 2_000_000, 3_600_000, 1f), MobSpawnType.NATURAL, null);
                        if (seed == 2) { dress(e); if (e instanceof AgeableMob a) a.setBaby(true); }
                        var tag = new CompoundTag();
                        method(cls, "addAdditionalSaveData", 1).invoke(e, tag);
                        if (m.startsWith("read")) { Entity other = make(type, 77, 1, 0); way.invoke(other, tag); tag = new CompoundTag(); method(cls, "addAdditionalSaveData", 1).invoke(other, tag); }
                        var out = new TreeMap<String, String>();
                        Watch.strengths(e, tag, out);
                        Watch.flat("", tag, out);
                        return out;
                    } finally { clean(); }
                });
                if (said != null) Scene.question("entity-" + m + "/" + kind, "seed=" + Scene.seed(n) + (n > 0 ? " spawned=1" : "") + (n == 2 ? " armour=1 young=1" : ""), said);
            }
        }
    }

    /** A shot that meets a mob, a player, a block. */
    static void hits() throws Exception {
        for (var t : List.of(EntityType.ZOMBIE, EntityType.PLAYER, EntityType.ENDERMAN)) {
            Setup at = e -> { if (e instanceof Projectile p) p.setOwner(helper(EntityType.SKELETON, 0, -4)); e.setDeltaMovement(0, -0.1, 1.5); target = helper(t, 0, 0.8); return new Object[] { new EntityHitResult(target) }; };
            ask("onHitEntity", 1, "whom=" + EntityType.getKey(t).getPath(), 2, at);
            ask("onHit", 1, "whom=" + EntityType.getKey(t).getPath(), 2, at);
        }
        Setup at = e -> { if (e instanceof Projectile p) p.setOwner(helper(EntityType.SKELETON, 0, -4)); e.setDeltaMovement(0, -1.5, 0.1); return new Object[] { new BlockHitResult(Watch.AT, Direction.UP, Scene.MID.below(), false) }; };
        ask("onHitBlock", 1, "", 2, at);
        ask("onHit", 1, "", 2, at);
    }

    /** A tick, and twenty; by day, burning, young, and with a wish to go south. */
    static void move(String where) throws Exception {
        Entity one = make(type, 1, 0, 0);
        cls = one.getClass();
        clean();
        for (String m : List.of("tick", "baseTick", "aiStep", "customServerAiStep")) {
            ask(m, 0, "in=" + where, where.equals("ground") ? 2 : 1, e -> new Object[0]);
            if (where.equals("ground") && !m.equals("customServerAiStep")) {
                ask(m, 0, "in=ground fire=100", e -> { e.setRemainingFireTicks(100); return new Object[0]; });
                ask(m, 0, "in=ground young=1", e -> { if (e instanceof AgeableMob a) a.setBaby(true); if (e instanceof net.minecraft.world.entity.monster.Zombie z) z.setBaby(true); return new Object[0]; });
                // One at a time: vanilla works through several in the order of where they lie in memory.
                for (boolean bad : new boolean[] { true, false }) ask(m, 0, "in=ground effects=" + (bad ? "poison:0,speed:1" : "regeneration:1,speed:1") + (bad ? "" : " health=1"), e -> { if (e instanceof LivingEntity l) { if (!bad) l.setHealth(1); for (var f : List.of(new MobEffectInstance(bad ? MobEffects.POISON : MobEffects.REGENERATION, 25, bad ? 0 : 1), new MobEffectInstance(MobEffects.MOVEMENT_SPEED, 25, 1))) l.addEffect(f); } return new Object[0]; });
            }
        }
        for (Vec3 to : List.of(new Vec3(0, 0, 1), new Vec3(0.5, 0, 0))) ask("travel", 1, "in=" + where + " x=" + Watch.number(to.x) + " z=" + Watch.number(to.z) + " motion=0.1,0.2,0", e -> { e.setDeltaMovement(0.1, 0.2, 0); if (e instanceof LivingEntity l) l.setSpeed(0.25f); if (!where.equals("ground")) { e.setOnGround(false); } return new Object[] { to }; });
        Method tick = method(cls, "tick", 0);
        if (tick == null || type == EntityType.PLAYER) return;
        long seed = Scene.seed(1);
        for (boolean still : new boolean[] { false, true }) {
            if (still && !(one instanceof Mob)) continue;
            String said = Watch.thrice("tick x20", () -> {
                try {
                    Entity e = make(type, seed, 0, 0);
                    if (still) ((Mob) e).setNoAi(true);
                    dice(e, seed);
                    Watch.start(e);
                    for (int n = 0; n < 20 && !e.isRemoved(); n++) { e.setOldPosAndRot(); e.tickCount++; e.tick(); }
                    return Watch.seen(e, null);
                } finally { clean(); }
            });
            if (said != null) Scene.question("entity-tick/" + kind, "seed=" + seed + " in=" + where + " ticks=20" + (still ? " mindless=1" : ""), said);
        }
    }
}
