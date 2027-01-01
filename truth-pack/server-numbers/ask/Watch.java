import io.netty.buffer.Unpooled;
import java.util.*;
import java.util.stream.*;
import com.mojang.authlib.GameProfile;
import net.minecraft.core.*;
import net.minecraft.core.registries.*;
import net.minecraft.nbt.*;
import net.minecraft.network.*;
import net.minecraft.network.protocol.*;
import net.minecraft.network.protocol.game.*;
import net.minecraft.server.level.*;
import net.minecraft.server.network.*;
import net.minecraft.world.entity.*;
import net.minecraft.world.entity.item.ItemEntity;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.phys.Vec3;

/** Sees what one act of vanilla's did: to whoever it was done to, to what else is there, to the blocks, and what a player close by was sent.
 *  Said as `name=value` in the order of the names, no spaces, decimals to four places; what did not change is not said. */
final class Watch {
    static final ServerLevel level = Scene.level;
    static Vec3 AT = new Vec3(Scene.MID.getX() + 0.5, Scene.MID.getY(), Scene.MID.getZ() + 0.5);
    /** What the listening player was sent since `start`. */
    static final List<Packet<?>> sent = new ArrayList<>();
    private static final Map<String, String> before = new TreeMap<>();
    private static final Set<Entity> there = new HashSet<>();

    /** A player with a connection that keeps what it is sent. The first one made hears what the level tells everybody near. */
    static ServerPlayer player(String name) {
        var profile = new GameProfile(UUID.nameUUIDFromBytes(name.getBytes()), name);
        var p = new ServerPlayer(Vanilla.server, level, profile, ClientInformation.createDefault());
        var wire = new Connection(PacketFlow.SERVERBOUND) {
            @Override public void send(Packet<?> packet) { sent.add(packet); }
            @Override public void send(Packet<?> packet, PacketSendListener after) { sent.add(packet); }
            @Override public void send(Packet<?> packet, PacketSendListener after, boolean flush) { sent.add(packet); }
            @Override public boolean isConnected() { return true; }
        };
        p.connection = new ServerGamePacketListenerImpl(Vanilla.server, wire, p, CommonListenerCookie.createInitial(profile, false));
        p.moveTo(AT.x + 2, AT.y, AT.z, 90, 0);
        return p;
    }
    static ServerPlayer ear;
    static void listen() { ear = player("ear"); ear.moveTo(AT.x, AT.y + 5, AT.z); Vanilla.server.getPlayerList().getPlayers().add(ear); }

    // ---- words ----

    static String number(double v) {
        if (Double.isNaN(v) || Double.isInfinite(v)) return String.valueOf(v);
        if (v == Math.rint(v) && Math.abs(v) < 1e15) return String.valueOf((long) v);
        String s = String.format(Locale.ROOT, "%.4f", v);
        int end = s.length(); while (s.charAt(end - 1) == '0') end--; if (s.charAt(end - 1) == '.') end--;
        s = s.substring(0, end);
        return s.equals("-0") ? "0" : s;
    }
    static String word(String s) { return s.replace("minecraft:", "").replaceAll("\\s", "_"); }
    /** A tag laid flat: `Pos.1`, `Item.count`. */
    static void flat(String at, Tag t, Map<String, String> out) {
        switch (t) {
            case CompoundTag c -> { for (String k : c.getAllKeys()) flat(at.isEmpty() ? word(k) : at + "." + word(k), c.get(k), out); }
            case CollectionTag<?> l when !l.isEmpty() || !(l instanceof ListTag) -> { for (int i = 0; i < l.size(); i++) flat(at + "." + i, (Tag) l.get(i), out); }
            case NumericTag n -> out.put(at, n instanceof DoubleTag || n instanceof FloatTag ? number(n.getAsDouble()) : n.getAsNumber().toString());
            case StringTag s -> out.put(at, word(s.getAsString()).replaceAll("\\[\\d\\d:\\d\\d:\\d\\d\\]", "[clock]"));
            default -> {}
        }
    }
    static String sound(net.minecraft.sounds.SoundEvent s) { return s == null ? "none" : word(s.getLocation().toString()); }
    static String stack(ItemStack s) { return s.isEmpty() ? "empty" : AskRecipes.said(s); }
    static String kind(Entity e) { return EntityType.getKey(e.getType()).getPath(); }

    /** Takes the attributes and effects out of a tag and says them by name: vanilla lists them in the order of where they lie in memory. */
    static void strengths(Entity e, CompoundTag tag, Map<String, String> out) {
        // Effects likewise.
        if (tag.get("active_effects") instanceof ListTag all) { for (Tag one : all) flat("effect." + word(((CompoundTag) one).getString("id")), one, out); tag.remove("active_effects"); }
        // What is said of somebody lies in the order of where its kinds lie in memory.
        if (tag.get("Gossips") instanceof ListTag all) { var by = new ArrayList<Tag>(all); by.sort(Comparator.comparing(Tag::toString)); all.clear(); all.addAll(by); }
        // An attribute is written once somebody has looked it up; said only when it is not what its kind starts with.
        if (e instanceof LivingEntity l && tag.get("attributes") instanceof ListTag list) {
            var born = net.minecraft.world.entity.ai.attributes.DefaultAttributes.getSupplier((EntityType<? extends LivingEntity>) l.getType());
            for (Tag one : list) if (one instanceof CompoundTag a) {
                var what = BuiltInRegistries.ATTRIBUTE.getHolder(net.minecraft.resources.ResourceLocation.parse(a.getString("id"))).orElseThrow();
                String mods = a.getList("modifiers", 10).stream().map(m -> (CompoundTag) m).map(m -> "+" + word(m.getString("id")) + ":" + number(m.getDouble("amount")) + ":" + m.getString("operation")).sorted().collect(Collectors.joining());
                if (!mods.isEmpty() || !born.hasAttribute(what) || Math.abs(a.getDouble("base") - born.getBaseValue(what)) > 1e-6) out.put("attribute." + word(a.getString("id")), number(a.getDouble("base")) + mods);
            }
            tag.remove("attributes");
        }
    }
    /** Everything that can be read off a creature: what it is saved as, what clients are told of it, and what it is up to. Where it is and how
     *  it moves are told from the scene's middle. */
    static Map<String, String> state(Entity e) {
        var out = new TreeMap<String, String>();
        var tag = new CompoundTag();
        e.saveWithoutId(tag);
        for (String k : List.of("UUID", "Pos", "Paper.Origin")) tag.remove(k);
        strengths(e, tag, out);
        flat("", tag, out);
        out.put("x", number(e.getX() - AT.x)); out.put("y", number(e.getY() - AT.y)); out.put("z", number(e.getZ() - AT.z));
        var told = e.getEntityData().getNonDefaultValues();
        if (told != null) for (var v : told) out.put("told." + v.id(), told(v.value()));
        if (e.isRemoved()) out.put("removed", e.getRemovalReason().name().toLowerCase(Locale.ROOT));
        if (e.invulnerableTime > 0) out.put("safe-ticks", "" + e.invulnerableTime);
        if (e.getVehicle() != null) out.put("rides", kind(e.getVehicle()));
        if (!e.getPassengers().isEmpty()) out.put("carries", e.getPassengers().stream().map(Watch::kind).collect(Collectors.joining(",")));
        if (e instanceof Mob m && m.getTarget() != null) out.put("target", kind(m.getTarget()));
        if (e instanceof LivingEntity l && l.getLastHurtByMob() != null) out.put("hurt-by", kind(l.getLastHurtByMob()));
        return out;
    }
    static String told(Object v) {
        if (v instanceof Optional<?> o) return o.map(Watch::told).orElse("none");
        if (v instanceof Float f) return number(f);
        if (v instanceof ItemStack s) return stack(s);
        if (v instanceof BlockState b) return "" + Scene.id(b);
        if (v instanceof Holder<?> h) return h.unwrapKey().map(k -> k.location().getPath()).orElse("own");
        if (v instanceof net.minecraft.network.chat.Component c) return word(c.getString());
        if (v instanceof UUID) return "somebody";
        if (v instanceof Tag t) { var m = new TreeMap<String, String>(); flat("", t, m); return m.toString().replace(" ", ""); }
        if (v instanceof BlockPos p) return rel(p);
        if (v instanceof Number || v instanceof Boolean || v instanceof Enum<?>) return String.valueOf(v).toLowerCase(Locale.ROOT);
        if (v instanceof net.minecraft.world.entity.npc.VillagerData d) return d.getType() + "," + d.getProfession() + "," + d.getLevel();
        if (v instanceof List<?> l) return l.stream().map(Watch::told).collect(Collectors.joining(",", "[", "]"));
        return v.getClass().getSimpleName();
    }
    static String rel(BlockPos p) { return (p.getX() - Scene.MID.getX()) + "," + (p.getY() - Scene.MID.getY()) + "," + (p.getZ() - Scene.MID.getZ()); }

    // ---- dice ----

    /** Sets every die an act can throw but a creature's own: the level's, the one all sensors share, each loot table's sequence, and Java's. */
    static void dice(long seed) {
        level.random.setSeed(seed);
        // Which column of a chunk is ticked goes by a number of the level's own, begun by a die no seed reaches.
        Vanilla.set(net.minecraft.world.level.Level.class, level, "randValue", (int) seed);
        ((net.minecraft.util.RandomSource) Vanilla.get(net.minecraft.world.entity.ai.sensing.Sensor.class, null, "RANDOM")).setSeed(seed);
        level.getRandomSequences().clear();
        level.getRandomSequences().setSeedDefaults((int) seed, false, false);
        Math.random();
        try {
            var f = Class.forName("java.lang.Math$RandomNumberGeneratorHolder").getDeclaredField("randomNumberGenerator");
            f.setAccessible(true);
            ((Random) f.get(null)).setSeed(seed);
        } catch (ReflectiveOperationException x) { throw new RuntimeException(x); }
    }
    /** Numbers the next creatures from the same number again: half of what a mob thinks of, it thinks of on odd ticks by its number. */
    static void count() { ((java.util.concurrent.atomic.AtomicInteger) Vanilla.get(Entity.class, null, "ENTITY_COUNTER")).set(1000); }

    // ---- an act ----

    static Iterable<Entity> all() { var out = new ArrayList<Entity>(); level.getAllEntities().forEach(out::add); return out; }
    /** Whether what blocks hold and what ticks are waited for is watched too; and who else is, said as `other.<name>`. */
    static boolean deep;
    static Entity beside;
    /** Whether it was put down there, in water of the scene, and did not fall. */
    static boolean low;
    private static Map<String, String> held() {
        var out = new TreeMap<String, String>();
        for (int c = 0; c < 4; c++) for (var b : level.getChunk(c & 1, c >> 1).getBlockEntities().values()) {
            var tag = b.saveCustomOnly(Vanilla.registries);
            flat("at:" + rel(b.getBlockPos()), tag, out);
        }
        String waits = Scene.waits();
        if (!waits.isEmpty()) out.put("waits", waits.replace(' ', '+'));
        return out;
    }
    static void start(Entity of) { start(of, null); }
    static void start(Entity of, Entity other) { beside = other; before.clear(); if (deep) before.putAll(held()); if (other != null) state(other).forEach((k, v) -> before.put("other." + k, v)); if (of != null) before.putAll(state(of)); there.clear(); all().forEach(there::add); sent.clear(); }
    /** What is otherwise since `start`; `answer` is what the call itself gave back, or null. */
    static Map<String, String> seen(Entity of, Object answer) {
        var out = new TreeMap<String, String>();
        if (answer != null) out.put("answer", answer instanceof Double || answer instanceof Float ? number(((Number) answer).doubleValue()) : word(String.valueOf(answer)));
        if (of != null || deep || beside != null) {
            var now = of == null ? new TreeMap<String, String>() : state(of);
            if (deep) now.putAll(held());
            if (beside != null) state(beside).forEach((k, v) -> now.put("other." + k, v));
            now.forEach((k, v) -> { if (!v.equals(before.get(k))) out.put(k, v); });
            for (String k : before.keySet()) if (!now.containsKey(k)) out.put(k, "gone");
        }
        // One that jumped off the scene stands on the flat world far below, where nobody else has a floor.
        if (of != null && !low && of.getY() - AT.y < -60) for (String k : List.of("x", "y", "z")) out.put(k, "?");
        var born = new ArrayList<String>();
        var flung = new ArrayList<String>();
        // How far a shot strays is by its own dice: how it flies is said apart from what came and where.
        for (Entity e : all()) if (!there.contains(e) && !e.isRemoved()) { String one = born(e); int at = one.indexOf('~'); if (deep && at > 0 && e instanceof net.minecraft.world.entity.projectile.Projectile) { flung.add(one.substring(at + 1)); one = one.substring(0, at); } born.add(one); }
        Collections.sort(flung);
        if (!flung.isEmpty()) out.put("flies", String.join("+", flung));
        Collections.sort(born);
        if (!born.isEmpty()) out.put("came", String.join("+", born));
        for (Entity e : there) if (e != of && e.isRemoved()) out.merge("went", kind(e), (a, b) -> a + "+" + b);
        String blocks = Scene.changes();
        if (!blocks.isEmpty()) out.put("blocks", blocks.replace(' ', '+'));
        String heard = sent.stream().map(Watch::heard).filter(Objects::nonNull).collect(Collectors.joining("+"));
        if (!heard.isEmpty()) out.put("heard", heard);
        return out;
    }
    static String born(Entity e) {
        String what = e instanceof ItemEntity i ? stack(i.getItem()) : e instanceof ExperienceOrb o ? "orb*" + o.getValue() : kind(e);
        // An orb flings itself by dice of its own.
        if (e instanceof ExperienceOrb) return what;
        Vec3 v = e.getDeltaMovement();
        return what + "@" + number(e.getX() - AT.x) + "," + number(e.getY() - AT.y) + "," + number(e.getZ() - AT.z) + "~" + number(v.x) + "," + number(v.y) + "," + number(v.z);
    }
    /** What a packet says that a player hears, sees or reads at once. What it says of the world is read off the world. */
    static String heard(Packet<?> p) {
        return switch (p) {
            case ClientboundSoundPacket s -> "sound:" + sound(s.getSound().value()) + "," + number(s.getVolume()) + "," + number(s.getPitch());
            case ClientboundSoundEntityPacket s -> "sound:" + sound(s.getSound().value()) + "," + number(s.getVolume()) + "," + number(s.getPitch());
            case ClientboundLevelEventPacket s -> "event:" + s.getType() + "," + s.getData();
            case ClientboundExplodePacket s -> "blast:" + number(s.getPower());
            case ClientboundSystemChatPacket s -> "says:" + said(s.content());
            case ClientboundOpenScreenPacket s -> "opens:" + BuiltInRegistries.MENU.getKey(s.getType()).getPath() + "," + said(s.getTitle());
            case ClientboundBlockEventPacket s -> "block:" + rel(s.getPos()) + "," + s.getB0() + "," + s.getB1();
            case ClientboundOpenBookPacket s -> "opens:book";
            case ClientboundOpenSignEditorPacket s -> "opens:sign";
            case ClientboundHorseScreenOpenPacket s -> "opens:horse";
            case ClientboundMerchantOffersPacket s -> "offers:" + s.getOffers().size();
            case ClientboundCooldownPacket s -> "waits:" + BuiltInRegistries.ITEM.getKey(s.item()).getPath() + "," + s.duration();
            case ClientboundGameEventPacket s -> "game:" + number(s.getParam());
            default -> null;
        };
    }
    /** A text by its key and what is put in it, as every language says it. */
    static String said(net.minecraft.network.chat.Component c) {
        String own = c.getContents() instanceof net.minecraft.network.chat.contents.TranslatableContents t
            ? t.getKey() + (t.getArgs().length == 0 ? "" : Arrays.stream(t.getArgs()).map(a -> a instanceof net.minecraft.network.chat.Component x ? said(x) : word(String.valueOf(a))).collect(Collectors.joining(",", "(", ")")))
            : c.getContents() instanceof net.minecraft.network.chat.contents.PlainTextContents t ? word(t.text()) : c.getContents().type().id();
        return own + c.getSiblings().stream().map(Watch::said).collect(Collectors.joining());
    }
    static String line(Map<String, String> seen) { return seen.isEmpty() ? "nothing" : seen.entrySet().stream().map(e -> e.getKey() + "=" + e.getValue()).collect(Collectors.joining(" ")); }

    /** An act done afresh each time; `act` sets everything up, calls `start` and gives back what it saw. */
    interface Act { Map<String, String> run() throws Throwable; }
    static final Map<String, Integer> refused = new TreeMap<>();
    static int unsteady;
    /** How often one is asked before it is believed; a family too long for three asks twice, and the second recording is what else would show it. */
    static int times = 3;
    /** Asks three times. What comes out otherwise each time hangs on dice vanilla throws as a creature is made, which no seed reaches: that is not asked for,
     *  and what is left is written down. Null when vanilla itself cannot do it. */
    static String thrice(String what, Act act) { return thrice(what, null, act); }
    /** With what came of it once already. */
    static String thrice(String what, Map<String, String> once, Act act) {
        Map<String, String> sure = once == null ? null : new TreeMap<>(once);
        // Where one value wavers others may, that came out alike three times by chance: then it is asked ten times.
        for (int n = once == null ? 0 : 1; n < times || n < 10 && sure.containsValue("?"); n++) {
            Map<String, String> got;
            try { got = act.run(); }
            catch (Throwable t) { var c = t instanceof java.lang.reflect.InvocationTargetException && t.getCause() != null ? t.getCause() : t; refused.merge(what + ": " + c.getClass().getSimpleName() + " " + String.valueOf(c.getMessage()).split("\n")[0], 1, Integer::sum); return null; }
            if (sure == null) { sure = new TreeMap<>(got); continue; }
            var first = sure;
            for (String k : Stream.concat(first.keySet().stream(), got.keySet().stream()).distinct().toList()) if (!Objects.equals(first.get(k), got.get(k))) { sure.put(k, "?"); }
        }
        // What is not sure is said to be so, for whoever answers has to know not to be asked it.
        for (String v : sure.values()) if (v.equals("?")) unsteady++;
        return line(sure);
    }
}
