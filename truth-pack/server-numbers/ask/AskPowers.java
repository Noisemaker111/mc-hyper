import java.nio.file.Path;
import java.util.*;
import java.util.stream.*;
import net.minecraft.core.*;
import net.minecraft.core.registries.*;
import net.minecraft.nbt.*;
import net.minecraft.resources.*;
import net.minecraft.server.level.*;
import net.minecraft.world.damagesource.*;
import net.minecraft.world.effect.*;
import net.minecraft.world.entity.*;
import net.minecraft.world.entity.ai.attributes.*;
import net.minecraft.world.entity.projectile.*;
import net.minecraft.world.item.*;
import net.minecraft.world.item.enchantment.*;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.phys.Vec3;

/** What effects and enchantments are and do, each at every strength it comes in: `Q effect-<method>/<effect> seed=<n> strength=<0 is I> …`,
 *  `Q enchantment-effect/<enchantment>~<what> level=<n> held=<item> …`. */
final class AskPowers {
    static ServerLevel level;

    interface Do { Object of(LivingEntity e) throws Exception; }
    static String who = "zombie";
    static void ask(String thing, String told, int seeds, java.util.function.Consumer<LivingEntity> first, java.util.function.Function<LivingEntity, Entity> other, Do act) throws Exception {
        var had = new HashSet<String>();
        for (int n = 0, kept = 0; n < (seeds > 1 ? 24 : 1) && kept < seeds; n++) {
            long seed = Scene.seed(n);
            String said = Watch.thrice(thing.split("/")[0], () -> {
                try {
                    var e = (LivingEntity) AskMobs.make(EntityType.byString(who).orElseThrow(), seed, 0, 0);
                    if (e instanceof ServerPlayer p) { p.getFoodData().setFoodLevel(10); p.getFoodData().setSaturation(2); }
                    e.setHealth(10);
                    first.accept(e);
                    Entity o = other == null ? null : other.apply(e);
                    AskMobs.dice(e, seed);
                    Watch.start(e, o);
                    Object back = act.of(e);
                    return Watch.seen(e, back instanceof ItemStack s ? Watch.stack(s) : back);
                } finally { AskMobs.clean(); }
            });
            if (said == null) return;
            if (!had.add(said)) continue;
            kept++;
            Scene.question(thing, "seed=" + seed + " who=" + who + (told.isEmpty() ? "" : " " + told), said);
        }
    }
    static final java.util.function.Consumer<LivingEntity> NONE = e -> {};

    static void effects() throws Exception {
        for (Holder.Reference<MobEffect> h : BuiltInRegistries.MOB_EFFECT.holders().toList()) {
            MobEffect f = h.value(); String name = h.key().location().getPath();
            Scene.question("effect/" + name, "", "colour=" + f.getColor() + " at-once=" + f.isInstantenous());
            // Whether it does good and how it fades in only a client reads: PotionContents.addPotionTooltip, MobEffectInstance.BlendState.
            // Given, held to its last tick, and gone again.
            for (String w : List.of("zombie", "player")) { who = w; for (int s : new int[] { 0, 1 }) {
                ask("effect/" + name, "strength=" + s + " given=20", 1, NONE, null, e -> e.addEffect(new MobEffectInstance(h, 20, s)));
                ask("effect/" + name, "strength=" + s + " given=3 ticks=4", 1, NONE, null, e -> { e.addEffect(new MobEffectInstance(h, 3, s)); for (int n = 0; n < 4; n++) { var m = LivingEntity.class.getDeclaredMethod("tickEffects"); m.setAccessible(true); m.invoke(e); } return null; });
            } }
            var strengths = new TreeMap<String, List<String>>();
            for (int s = 0; s < 5; s++) f.createModifiers(s, (a, m) -> strengths.computeIfAbsent(a.unwrapKey().get().location().getPath(), k -> new ArrayList<>()).add(Watch.number(m.amount()) + ":" + m.operation().getSerializedName() + ":" + m.id().getPath()));
            for (var a : strengths.entrySet()) Scene.question("effect-attribute/" + name + "~" + a.getKey(), "strengths=0-4", String.join(",", a.getValue()));
            if (Vanilla.owner(f.getClass(), MobEffect.class, "shouldApplyEffectTickThisTick") != null) for (int s = 0; s < 6; s++) { int k = s; Scene.question("effect-shouldApplyEffectTickThisTick/" + name, "strength=" + s + " left=1-120", "yes=" + IntStream.rangeClosed(1, 120).filter(n -> f.shouldApplyEffectTickThisTick(n, k)).mapToObj(String::valueOf).collect(Collectors.joining(","))); }
            for (String w : List.of("zombie", "player", "cow")) for (int s : new int[] { 0, 1, 3 }) {
                who = w; String told = "strength=" + s;
                if (Vanilla.owner(f.getClass(), MobEffect.class, "applyEffectTick") != null) for (int hp : new int[] { 10, 1 }) ask("effect-applyEffectTick/" + name, told + " health=" + hp, 1, e -> e.setHealth(hp), null, e -> f.applyEffectTick(e, s));
                if (Vanilla.owner(f.getClass(), MobEffect.class, "applyInstantenousEffect") != null) for (double near : new double[] { 1, 0.5 }) ask("effect-applyInstantenousEffect/" + name, told + " near=" + Watch.number(near), 1, NONE, null, e -> { f.applyInstantenousEffect(null, null, e, s, near); return null; });
                if (Vanilla.owner(f.getClass(), MobEffect.class, "onEffectStarted") != null) ask("effect-onEffectStarted/" + name, told, 1, e -> { e.addEffect(new MobEffectInstance(h, 20, s)); e.setAbsorptionAmount(0); }, null, e -> { f.onEffectStarted(e, s); return null; });
                if (Vanilla.owner(f.getClass(), MobEffect.class, "onMobRemoved") != null) for (var why : List.of(Entity.RemovalReason.KILLED, Entity.RemovalReason.DISCARDED)) ask("effect-onMobRemoved/" + name, told + " why=" + why.name().toLowerCase(Locale.ROOT), 2, NONE, null, e -> { f.onMobRemoved(e, s, why); return null; });
                if (Vanilla.owner(f.getClass(), MobEffect.class, "onMobHurt") != null) ask("effect-onMobHurt/" + name, told, 2, NONE, null, e -> { f.onMobHurt(e, s, e.damageSources().generic(), 3); return null; });
            }
        }
    }

    // ---- enchantments ----

    static String on(Holder<Enchantment> h) {
        var likely = List.of("diamond_sword", "diamond_axe", "bow", "crossbow", "trident", "mace", "fishing_rod", "diamond_pickaxe", "diamond_helmet", "diamond_chestplate", "diamond_leggings", "diamond_boots");
        for (String i : likely) if (h.value().canEnchant(AskLoot.item(i))) return i;
        return "diamond_sword";
    }
    static ItemStack with(String item, Holder<Enchantment> h, int n) { var s = AskLoot.item(item); s.enchant(h, n); return s; }
    static void enchantments() throws Exception {
        who = "player";
        for (Holder.Reference<Enchantment> h : AskItems.spells()) {
            Enchantment e = h.value(); String name = h.key().location().getPath(), item = on(h);
            var out = new TreeMap<String, String>();
            Watch.flat("", Enchantment.DIRECT_CODEC.encodeStart(Vanilla.registries.createSerializationContext(NbtOps.INSTANCE), e).getOrThrow(), out);
            Scene.question("enchantment/" + name, "", Watch.line(out));
            for (int n = e.getMinLevel(); n <= e.getMaxLevel(); n++) Scene.question("enchantment/" + name, "asked=cost level=" + n, "from=" + e.getMinCost(n) + " to=" + e.getMaxCost(n));
            Scene.question("enchantment/" + name, "asked=beside", "yes=" + AskItems.spells().stream().filter(o -> o != h && Enchantment.areCompatible(h, o)).map(o -> o.key().location().getPath()).collect(Collectors.joining(",")));
            for (var c : e.effects()) { String what = BuiltInRegistries.ENCHANTMENT_EFFECT_COMPONENT_TYPE.getKey(c.type()).getPath(); for (int n = 1; n <= e.getMaxLevel(); n++) works("enchantment-effect/" + name + "~" + what, what, h, item, n); }
        }
    }
    static EquipmentSlot slot(String item) { var s = AskLoot.item(item); return s.getItem() instanceof Equipable q ? q.getEquipmentSlot() : EquipmentSlot.MAINHAND; }
    static final List<String> FOES = List.of("zombie", "spider", "cow", "drowned", "cod", "player", "armadillo");
    static void works(String thing, String what, Holder<Enchantment> h, String item, int n) throws Exception {
        String told = "level=" + n + " held=" + item;
        EquipmentSlot at = slot(item);
        java.util.function.Consumer<LivingEntity> worn = e -> e.setItemSlot(at, with(item, h, n));
        java.util.function.Function<LivingEntity, ItemStack> it = e -> e.getItemBySlot(at);
        switch (what) {
            case "attributes" -> { var said = new ArrayList<String>(); for (var g : EquipmentSlotGroup.values()) EnchantmentHelper.forEachModifier(with(item, h, n), g, (a, m) -> { if (m.id().getPath().startsWith("enchantment.")) said.add(g.getSerializedName() + ":" + a.unwrapKey().get().location().getPath() + ":" + Watch.number(m.amount()) + ":" + m.operation().getSerializedName() + ":" + m.id().getPath()); }); Collections.sort(said); Scene.question(thing, told, said.isEmpty() ? "nothing" : String.join(",", said)); }
            case "damage", "smash_damage_per_fallen_block", "armor_effectiveness", "knockback" -> { for (String foe : FOES) ask(thing, told + " whom=" + foe, 1, worn, e -> AskMobs.helper(EntityType.byString(foe).orElseThrow(), 0, 2), e -> { var by = e.damageSources().playerAttack((ServerPlayer) e); var s = it.apply(e); e.fallDistance = 5; return Watch.number(switch (what) { case "damage" -> EnchantmentHelper.modifyDamage(level, s, Watch.beside, by, 5); case "knockback" -> EnchantmentHelper.modifyKnockback(level, s, Watch.beside, by, 1); case "armor_effectiveness" -> EnchantmentHelper.modifyArmorEffectiveness(level, s, Watch.beside, by, 1); default -> EnchantmentHelper.modifyFallBasedDamage(level, s, Watch.beside, by, 1); }); }); }
            // Those the harm comes from stand there before it is looked at, and did not come of it.
            case "damage_protection", "damage_immunity" -> { var from = new HashMap<String, DamageSource>(); ask(thing, told + " from=" + String.join(",", AskMobs.HARM), 1, e -> { worn.accept(e); for (String k : AskMobs.HARM) from.put(k, AskMobs.source(k)); }, null, e -> what.equals("damage_protection")
                ? AskMobs.HARM.stream().map(k -> k + ":" + Watch.number(EnchantmentHelper.getDamageProtection(level, e, from.get(k)))).collect(Collectors.joining(","))
                : AskMobs.HARM.stream().filter(k -> EnchantmentHelper.isImmuneToDamage(level, e, from.get(k))).collect(Collectors.joining(",", "immune:", ""))); }
            case "post_attack" -> { for (String foe : List.of("zombie", "spider", "player")) for (boolean struck : new boolean[] { false, true }) { ask(thing, told + " whom=" + foe + (struck ? " struck=1" : ""), 3, worn, e -> AskMobs.helper(EntityType.byString(foe).orElseThrow(), 0, 2), e -> { e.fallDistance = 5; if (struck) EnchantmentHelper.doPostAttackEffects(level, e, e.damageSources().mobAttack((LivingEntity) Watch.beside)); else EnchantmentHelper.doPostAttackEffects(level, Watch.beside, e.damageSources().playerAttack((ServerPlayer) e)); return null; }); } }
            case "hit_block" -> { for (boolean storm : new boolean[] { false, true }) ask(thing, told + (storm ? " thunder=1" : ""), 1, e -> { worn.accept(e); level.setRainLevel(storm ? 1 : 0); level.setThunderLevel(storm ? 1 : 0); }, null, e -> { level.setBlock(Scene.MID.south(), Blocks.LIGHTNING_ROD.defaultBlockState(), 2); EnchantmentHelper.onHitBlock(level, it.apply(e), e, e, null, Vec3.atCenterOf(Scene.MID.south()), level.getBlockState(Scene.MID.south()), i -> {}); return null; }); level.setRainLevel(0); level.setThunderLevel(0); }
            case "item_damage" -> { for (String i : List.of(item, "diamond_chestplate")) ask(thing, told.replace("held=" + item, "held=" + i) + " rolls=40", 1, NONE, null, e -> { var s = with(i, h, n); var said = new StringBuilder(); for (int k = 0; k < 40; k++) said.append(EnchantmentHelper.processDurabilityChange(level, s, 1)); return said.toString(); }); }
            case "equipment_drops" -> ask(thing, told, 1, worn, null, e -> Watch.number(EnchantmentHelper.processEquipmentDropChance(level, e, e.damageSources().playerAttack((ServerPlayer) e), 0.085f)));
            case "location_changed" -> { for (var ground : List.of(Blocks.WATER, Blocks.SOUL_SAND, Blocks.STONE)) ask(thing, told + " over=" + Scene.name(ground), 2, e -> { worn.accept(e); for (int x = -2; x <= 2; x++) for (int z = -2; z <= 2; z++) level.setBlock(Scene.MID.offset(x, -1, z), ground.defaultBlockState(), 18); }, null, e -> { EnchantmentHelper.runLocationChangedEffects(level, e); return null; }); }
            case "tick" -> ask(thing, told + " over=soul_sand", 2, e -> { worn.accept(e); level.setBlock(Scene.MID.below(), Blocks.SOUL_SAND.defaultBlockState(), 18); e.setDeltaMovement(0.2, 0, 0); }, null, e -> { EnchantmentHelper.tickEffects(level, e); return null; });
            case "ammo_use" -> { for (String ammo : List.of("arrow", "spectral_arrow", "tipped_arrow")) ask(thing, told + " ammo=" + ammo, 1, worn, null, e -> EnchantmentHelper.processAmmoUse(level, it.apply(e), AskLoot.item(ammo), 1)); }
            case "projectile_piercing" -> ask(thing, told, 1, worn, null, e -> EnchantmentHelper.getPiercingCount(level, it.apply(e), new ItemStack(Items.ARROW)));
            case "projectile_spawned" -> ask(thing, told, 1, worn, e -> AskMobs.helper(EntityType.ARROW, 0, 1), e -> { EnchantmentHelper.onProjectileSpawned(level, it.apply(e), (AbstractArrow) Watch.beside, i -> {}); return null; });
            case "projectile_spread" -> ask(thing, told, 1, worn, null, e -> Watch.number(EnchantmentHelper.processProjectileSpread(level, it.apply(e), e, 0)));
            case "projectile_count" -> ask(thing, told, 1, worn, null, e -> EnchantmentHelper.processProjectileCount(level, it.apply(e), e, 1));
            case "trident_return_acceleration" -> ask(thing, told, 1, worn, null, e -> EnchantmentHelper.getTridentReturnToOwnerAcceleration(level, it.apply(e), e));
            case "fishing_time_reduction" -> ask(thing, told, 1, worn, null, e -> Watch.number(EnchantmentHelper.getFishingTimeReduction(level, it.apply(e), e)));
            case "fishing_luck_bonus" -> ask(thing, told, 1, worn, null, e -> EnchantmentHelper.getFishingLuckBonus(level, it.apply(e), e));
            case "block_experience" -> ask(thing, told, 1, worn, null, e -> EnchantmentHelper.processBlockExperience(level, it.apply(e), 5));
            case "mob_experience" -> ask(thing, told, 1, worn, null, e -> EnchantmentHelper.processMobExperience(level, e, e, 5));
            case "repair_with_xp" -> ask(thing, told, 1, worn, null, e -> EnchantmentHelper.modifyDurabilityToRepairFromXp(level, it.apply(e), 7));
            case "crossbow_charge_time" -> ask(thing, told, 1, worn, null, e -> Watch.number(EnchantmentHelper.modifyCrossbowChargingTime(it.apply(e), e, 1.25f)));
            case "trident_spin_attack_strength" -> ask(thing, told, 1, worn, null, e -> Watch.number(EnchantmentHelper.getTridentSpinAttackStrength(it.apply(e), e)));
            case "crossbow_charging_sounds" -> ask(thing, told, 1, worn, null, e -> EnchantmentHelper.pickHighestLevel(it.apply(e), EnchantmentEffectComponents.CROSSBOW_CHARGING_SOUNDS).map(c -> c.start().map(x -> Watch.sound(x.value())).orElse("none") + "," + c.mid().map(x -> Watch.sound(x.value())).orElse("none") + "," + c.end().map(x -> Watch.sound(x.value())).orElse("none")).orElse("none"));
            case "trident_sound" -> ask(thing, told, 1, worn, null, e -> EnchantmentHelper.pickHighestLevel(it.apply(e), EnchantmentEffectComponents.TRIDENT_SOUND).map(x -> Watch.sound(x.value())).orElse("none"));
            case "prevent_equipment_drop", "prevent_armor_change" -> ask(thing, told, 1, worn, null, e -> what.equals("prevent_equipment_drop") ? EnchantmentHelper.has(it.apply(e), EnchantmentEffectComponents.PREVENT_EQUIPMENT_DROP) : EnchantmentHelper.has(it.apply(e), EnchantmentEffectComponents.PREVENT_ARMOR_CHANGE));
            default -> System.out.println("nobody asks about " + what);
        }
    }

    public static void main(String[] args) throws Exception {
        Vanilla.boot(Path.of(System.getProperty("java.io.tmpdir"), "world"));
        level = AskItems.level = AskMobs.level = Scene.level;
        Scene.open("powers", args[0]);
        Watch.listen();
        new Scene().fill(-4, -1, -4, 4, -1, 4, Blocks.STONE.defaultBlockState()).lay();
        effects(); enchantments();
        Watch.refused.forEach((k, n) -> System.out.println("vanilla cannot: " + n + "x " + k));
        System.out.println(Watch.unsteady + " values hang on dice no seed reaches");
        Scene.close("powers");
        Runtime.getRuntime().halt(0);
    }
}
