// Writes ../mc-world/kinds_1211.blood: what each of 1.21.1's 130 kinds of entity is, asked of one of each: how big, what it
// starts with, what harms it, what it eats, what it is worth and what it sounds like.
//   With `ask` the folder truth-pack/server-numbers/ask, whose level of vanilla's own it stands them in:
//   javac -d <classes> -cp <mojang-named 1.21.1 jar>:<server libraries> Mobs.java <ask>/Vanilla.java
//   java -cp <classes>:<the same> Mobs <out.blood>
import com.mojang.authlib.GameProfile;
import java.lang.reflect.Method;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.*;
import java.util.function.Function;
import net.minecraft.core.Holder;
import net.minecraft.core.registries.*;
import net.minecraft.server.level.*;
import net.minecraft.tags.EntityTypeTags;
import net.minecraft.world.damagesource.*;
import net.minecraft.world.effect.*;
import net.minecraft.world.entity.*;
import net.minecraft.world.entity.ai.attributes.*;
import net.minecraft.world.entity.animal.*;
import net.minecraft.world.item.*;

public class Mobs {
    static Object call(Entity e, String name, Object... with) throws Exception {
        for (Class<?> c = e.getClass(); c != null; c = c.getSuperclass()) for (Method m : c.getDeclaredMethods())
            if (m.getName().equals(name) && m.getParameterCount() == with.length && !m.isBridge()) { m.setAccessible(true); return m.invoke(e, with); }
        throw new NoSuchMethodException(e.getClass() + "." + name);
    }
    static String sound(Object s) { return s == null ? "" : ((net.minecraft.sounds.SoundEvent) s).getLocation().getPath(); }

    static int worth(LivingEntity l) throws Exception {
        var said = new HashSet<Object>();
        for (int n = 0; n < 40; n++) said.add(call(l, "getBaseExperienceReward"));
        if (said.size() == 1) return (Integer) said.iterator().next();
        if (!said.equals(Set.of(1, 2, 3))) throw new IllegalStateException("" + said);
        return -1;
    }
    static boolean young(LivingEntity l, String asks) throws Exception {
        if (!(l instanceof Mob m)) return (Boolean) call(l, asks);
        m.setBaby(true);
        boolean yes = (Boolean) call(l, asks);
        m.setBaby(false);
        return yes;
    }

    /** What it writes of itself, less what is rolled for it as it is made and where it hangs. */
    static String saved(Entity e) throws Exception {
        var tag = new net.minecraft.nbt.CompoundTag();
        if (!(e instanceof ServerPlayer)) call(e, "addAdditionalSaveData", tag);
        if (e instanceof Mob) { tag.putShort("Air", (short) e.getMaxAirSupply()); tag.putInt("PortalCooldown", 0); tag.putBoolean("Invulnerable", false); }
        for (String rolled : List.of("attributes", "Offers", "EggLayTime", "scute_time", "TileX", "TileY", "TileZ", "Owner")) tag.remove(rolled);
        if (e instanceof net.minecraft.world.entity.monster.ZombieVillager) tag.getCompound("VillagerData").putString("profession", "minecraft:none");
        return tag.toString();
    }
    /** Another of its kind that has read tags with nothing in them, or itself where it has none to read or will not. */
    static Entity told(Entity e, ServerLevel level) throws Exception {
        if (e instanceof ServerPlayer) return e;
        Entity other = e.getType().create(level);
        other.setPos(e.position());
        call(other, "readAdditionalSaveData", new net.minecraft.nbt.CompoundTag());
        return other;
    }

    static List<Entity> all = new ArrayList<>();
    static String each(Function<Entity, Object> of) { List<String> out = new ArrayList<>(); for (Entity e : all) out.add("" + of.apply(e)); return String.join(", ", out); }
    interface Asked { Object of(LivingEntity e) throws Exception; }
    static Function<Entity, Object> living(Object otherwise, Asked of) { return e -> { if (!(e instanceof LivingEntity l)) return otherwise; try { return of.of(l); } catch (Exception x) { throw new RuntimeException(EntityType.getKey(e.getType()) + "", x); } }; }

    static final StringBuilder out = new StringBuilder();
    static void numbers(String says, String from, String name, String type, String values) {
        out.append("\n/// ").append(says).append("\n///\n/// @derived net/minecraft/").append(from).append("\npub const ").append(name).append(": [").append(type).append("; ").append(values.split(", ").length).append("] = [").append(values).append("]\n");
    }
    static void words(String says, String from, String name, String value) {
        out.append("\n/// ").append(says).append("\n///\n/// @derived net/minecraft/").append(from).append("\npub const ").append(name).append(": str = \"").append(value.replace("\\", "\\\\").replace("\"", "\\\"")).append("\"\n");
    }

    public static void main(String[] args) throws Exception {
        Vanilla.boot(Path.of(System.getProperty("java.io.tmpdir"), "mobs-world"));
        ServerLevel level = Vanilla.level;
        for (EntityType<?> type : BuiltInRegistries.ENTITY_TYPE) {
            Entity e = type == EntityType.PLAYER ? new ServerPlayer(Vanilla.server, level, new GameProfile(new UUID(1, 1), "hero"), ClientInformation.createDefault()) : type.create(level);
            e.setPos(16.5, 300, 16.5);
            e.setOnGround(true);
            all.add(e);
        }
        var harms = Vanilla.registries.registryOrThrow(Registries.DAMAGE_TYPE).holders().sorted(Comparator.comparing(h -> h.key().location().toString())).toList();
        List<Holder.Reference<MobEffect>> effects = BuiltInRegistries.MOB_EFFECT.holders().toList();
        if (harms.size() > 64 || effects.size() > 64) throw new IllegalStateException("no longer one bit each");
        var nature = new ArrayList<String>();

        numbers("How wide each kind is.", "world/entity/EntityType.getWidth", "KIND_WIDTHS_1211", "f32", each(e -> e.getType().getWidth()));
        numbers("How tall each kind stands.", "world/entity/EntityType.getHeight", "KIND_HEIGHTS_1211", "f32", each(e -> e.getType().getHeight()));
        numbers("How high the eyes of each kind are.", "world/entity/Entity.getEyeHeight", "KIND_EYES_1211", "f32", each(e -> e.getEyeHeight()));
        numbers("How high a ledge each kind walks up.", "world/entity/Entity.maxUpStep", "KIND_STEPS_1211", "f32", each(e -> e.maxUpStep()));
        numbers("How many chunks away clients see each kind.", "world/entity/EntityType.clientTrackingRange", "KIND_SEEN_FROM_1211", "i32", each(e -> e.getType().clientTrackingRange()));
        numbers("Every how many ticks clients are told where it is.", "world/entity/EntityType.updateInterval", "KIND_TOLD_EVERY_1211", "i32", each(e -> e.getType().updateInterval()));
        numbers("The group whose room under the mob cap it takes: one of `KIND_GROUP_NAMES_1211`.", "world/entity/EntityType.getCategory", "KIND_GROUPS_1211", "u8", each(e -> e.getType().getCategory().ordinal()));
        var groups = new ArrayList<String>();
        for (var g : MobCategory.values()) groups.add(g.getName());
        words("The groups, in their own order.", "world/entity/MobCategory", "KIND_GROUP_NAMES_1211", String.join(" ", groups));

        List<Map.Entry<String, Function<Entity, Object>>> is = List.of(
            Map.entry("LIVES", e -> e instanceof LivingEntity),
            Map.entry("FIREPROOF", e -> e.getType().fireImmune()),
            Map.entry("UNDEAD", e -> e.getType().is(EntityTypeTags.UNDEAD)),
            Map.entry("DROWNS", living(false, l -> !l.canBreatheUnderwater())),
            Map.entry("PUSHED", e -> e.isPushable()),
            Map.entry("HIT", e -> e.isPickable()),
            Map.entry("SOLID", e -> e.canBeCollidedWith()),
            Map.entry("TELLS_SPEED", e -> e.getType().trackDeltas()),
            Map.entry("SAVED", e -> e.getType().canSerialize()),
            Map.entry("SUMMONED", e -> e.getType().canSummon()),
            Map.entry("SPAWNS_FAR", e -> e.getType().canSpawnFarFromPlayer()),
            Map.entry("LEFT_BEHIND", living(false, l -> l instanceof Mob m && m.removeWhenFarAway(129 * 129))),
            Map.entry("ANIMAL", e -> e instanceof Animal),
            Map.entry("DROPS_EXPERIENCE", living(false, l -> l.shouldDropExperience())),
            Map.entry("YOUNG_DROP_EXPERIENCE", living(false, l -> young(l, "shouldDropExperience"))),
            Map.entry("YOUNG_DROP_LOOT", living(false, l -> young(l, "shouldDropLoot"))),
            Map.entry("FROST_HURTS_MORE", e -> e.getType().is(EntityTypeTags.FREEZE_HURTS_EXTRA_TYPES)));
        numbers("What is true of each kind, one bit each: " + String.join(", ", is.stream().map(x -> "`" + x.getKey() + "`").toList()) + ".", "world/entity/Entity", "KIND_FACTS_1211", "u32",
            each(e -> { int bits = 0; for (int i = 0; i < is.size(); i++) if ((Boolean) is.get(i).getValue().apply(e)) bits |= 1 << i; return bits; }));

        numbers("The effects that never take hold of each kind, one bit each by number.", "world/entity/LivingEntity.canBeAffected", "KIND_EFFECT_PROOF_1211", "u64",
            each(living(0, l -> { long bits = 0; for (int i = 0; i < effects.size(); i++) if (!l.canBeAffected(new MobEffectInstance(effects.get(i), 100))) bits |= 1L << i; return Long.toUnsignedString(bits); })));
        numbers("The damage types that do each kind nothing, one bit each by number.", "world/entity/Entity.isInvulnerableTo", "KIND_HARM_PROOF_1211", "u64",
            each(e -> { long bits = 0; for (int i = 0; i < harms.size(); i++) if (e.isInvulnerableTo(new DamageSource(harms.get(i)))) bits |= 1L << i; return Long.toUnsignedString(bits); }));

        for (var f : net.minecraft.tags.DamageTypeTags.class.getFields()) {
            @SuppressWarnings("unchecked") var tag = (net.minecraft.tags.TagKey<DamageType>) f.get(null);
            long bits = 0;
            for (int i = 0; i < harms.size(); i++) if (harms.get(i).is(tag)) bits |= 1L << i;
            out.append("\n/// The damage types in `").append(tag.location().getPath()).append("`, one bit each by number.\n///\n/// @derived net/minecraft/tags/DamageTypeTags.").append(f.getName()).append("\npub const HARM_").append(f.getName()).append("_1211: u64 = ").append(Long.toUnsignedString(bits)).append("u64\n");
        }

        // Which attributes a kind has, one bit each, then the values of those it has in the order of their numbers.
        List<String> has = new ArrayList<>(), from = new ArrayList<>(), values = new ArrayList<>();
        for (Entity e : all) {
            long bits = 0;
            from.add("" + values.size());
            if (e instanceof LivingEntity) {
                @SuppressWarnings("unchecked") AttributeSupplier base = DefaultAttributes.getSupplier((EntityType<? extends LivingEntity>) e.getType());
                for (var a : BuiltInRegistries.ATTRIBUTE.holders().toList()) if (base.hasAttribute(a)) { bits |= 1L << BuiltInRegistries.ATTRIBUTE.getId(a.value()); values.add("" + base.getBaseValue(a)); }
            }
            has.add("" + bits);
        }
        numbers("The attributes each kind has, one bit each by number.", "world/entity/ai/attributes/DefaultAttributes", "KIND_ATTRIBUTES_1211", "u32", String.join(", ", has));
        numbers("Where each kind's attributes begin in `ATTRIBUTE_BASES_1211`.", "world/entity/ai/attributes/DefaultAttributes", "KIND_BASES_FROM_1211", "u16", String.join(", ", from));
        numbers("What every kind's attributes are to begin with, a kind's own in the order of their numbers.", "world/entity/ai/attributes/AttributeSupplier.getBaseValue", "ATTRIBUTE_BASES_1211", "f64", String.join(", ", values));

        numbers("The experience each kind is worth; -1 for one to three.", "world/entity/LivingEntity.getBaseExperienceReward", "KIND_WORTH_1211", "i32", each(living(0, l -> worth(l))));
        numbers("Whether what it wears makes it worth more.", "world/entity/Mob.getBaseExperienceReward", "KIND_GEAR_WORTH_1211", "bool", each(living(false, l -> {
            int bare = worth(l);
            if (!(l instanceof Mob) || bare <= 0) return false;
            l.setItemSlot(EquipmentSlot.HEAD, new ItemStack(Items.IRON_HELMET));
            boolean more = (Integer) call(l, "getBaseExperienceReward") > bare;
            l.setItemSlot(EquipmentSlot.HEAD, ItemStack.EMPTY);
            return more;
        })));

        numbers("How loud its voice is; a slime's and a magma cube's goes by its size, and this is the smallest's.", "world/entity/LivingEntity.getSoundVolume", "KIND_LOUDNESS_1211", "f32", each(living(1f, l -> call(l, "getSoundVolume"))));
        numbers("The ticks it is quiet for after it has made a sound.", "world/entity/Mob.getAmbientSoundInterval", "KIND_QUIET_1211", "i32", each(living(0, l -> l instanceof Mob m ? m.getAmbientSoundInterval() : 0)));
        numbers("The slider its sounds are under, by number.", "world/entity/Entity.getSoundSource", "KIND_SOUND_SOURCES_1211", "u8", each(e -> e.getSoundSource().ordinal()));
        var plain = Vanilla.level.damageSources().generic();
        List<String> voices = new ArrayList<>(), foods = new ArrayList<>();
        for (Entity e : all) {
            if (!(e instanceof LivingEntity l)) { voices.add(""); continue; }
            String idle = "";
            for (int n = 0; n < 60 && idle.isEmpty() && l instanceof Mob; n++) idle = sound(call(l, "getAmbientSound"));
            if (l instanceof Wolf) idle = "entity.wolf.ambient";
            voices.add(sound(call(l, "getHurtSound", plain)) + " " + sound(call(l, "getDeathSound")) + " " + idle + " " + sound(l.getFallSounds().small()) + " " + sound(l.getFallSounds().big()));
            if (Vanilla.owner(e.getClass(), Object.class, "isFood") != null) {
                var eats = new ArrayList<String>();
                for (Item i : BuiltInRegistries.ITEM) if (i != Items.AIR && (Boolean) call(e, "isFood", new ItemStack(i))) eats.add(BuiltInRegistries.ITEM.getKey(i).getPath());
                foods.add(EntityType.getKey(e.getType()).getPath() + "=" + String.join(" ", eats));
            }
        }
        words("`hurt death idle small-fall big-fall` of each kind by number, as it sounds on land, grown, unarmoured and at peace; nothing for a silence.", "world/entity/LivingEntity.getHurtSound", "KIND_VOICES_1211", String.join("|", voices));
        words("`kind=item item ...` for every animal and the tadpole: what it breeds, heals or is tamed on.", "world/entity/animal/Animal.isFood", "ANIMAL_FOODS_1211", String.join("|", foods));

        List<String> born = new ArrayList<>(), read = new ArrayList<>();
        for (Entity e : all) { born.add(saved(e)); read.add(saved(told(e, level))); }
        words("What each kind by number is saved with when nothing has happened to it yet, less where it is, what is rolled for it, and where it hangs.", "world/entity/Entity.addAdditionalSaveData", "KIND_SAVED_1211", String.join("|", born));
        words("The same once it has read tags that leave all of it out: a goat has no horns.", "world/entity/Entity.readAdditionalSaveData", "KIND_READ_1211", String.join("|", read));

        var homes = new ArrayList<String>();
        for (Holder.Reference<net.minecraft.world.level.biome.Biome> b : Vanilla.registries.registryOrThrow(Registries.BIOME).holders().toList()) {
            String rabbit = b.is(net.minecraft.tags.BiomeTags.SPAWNS_WHITE_RABBITS) ? "white" : b.is(net.minecraft.tags.BiomeTags.SPAWNS_GOLD_RABBITS) ? "gold" : "brown";
            String frog = b.is(net.minecraft.tags.BiomeTags.SPAWNS_COLD_VARIANT_FROGS) ? "cold" : b.is(net.minecraft.tags.BiomeTags.SPAWNS_WARM_VARIANT_FROGS) ? "warm" : "temperate";
            homes.add(b.key().location().getPath() + "=" + WolfVariants.getSpawnVariant(Vanilla.registries, b).unwrapKey().get().location().getPath() + " " + Fox.Type.byBiome(b).getSerializedName() + " " + rabbit + " " + frog + " " + net.minecraft.world.entity.npc.VillagerType.byBiome(b));
        }
        words("`biome=wolf fox rabbit frog villager`: which of each is born there.", "world/entity/animal/WolfVariants.getSpawnVariant", "BIOME_KINDS_1211", String.join("|", homes));

        Files.writeString(Path.of(args[0]), "/// GENERATED by ../oracle/Mobs.java from the 1.21.1 bytecode. Do not edit. @generated\nnamespace mc_world\n" + out);
        System.out.println(all.size() + " kinds, " + values.size() + " attributes, " + foods.size() + " animals");
        Runtime.getRuntime().halt(0);
    }
}
