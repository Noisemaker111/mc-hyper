// Writes ../mc-world/entities_1211.blood: what a client is told of every kind of entity when it comes into
// view, as each kind's own class gives it for a `/summon` with tags.
//   java -cp <mojang-named 1.21.1 jar>:<the server jar's own bundled libraries>:<a folder of its data/ and assets/> Entities.java <out.blood>
import com.mojang.serialization.Lifecycle;
import io.netty.buffer.Unpooled;
import java.lang.reflect.Field;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.*;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.protocol.game.ClientboundAddEntityPacket;
import net.minecraft.resources.RegistryDataLoader;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.RegistryLayer;
import net.minecraft.server.level.ServerEntity;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.packs.resources.MultiPackResourceManager;
import net.minecraft.tags.TagManager;
import net.minecraft.util.RandomSource;
import net.minecraft.world.entity.*;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.dimension.BuiltinDimensionTypes;

public class Entities {
    static sun.misc.Unsafe unsafe;
    static void set(Object on, Class<?> in, String name, Object value) throws Exception {
        Field f = in.getDeclaredField(name);
        unsafe.putObject(on, unsafe.objectFieldOffset(f), value);
    }

    /** Every kind in an entity tag, the tags inside it opened. */
    static void tagged(MultiPackResourceManager packs, String tag, Set<String> into) throws Exception {
        try (var in = packs.getResourceOrThrow(net.minecraft.resources.ResourceLocation.withDefaultNamespace("tags/entity_type/" + tag + ".json")).openAsReader()) {
            for (var v : com.google.gson.JsonParser.parseReader(in).getAsJsonObject().getAsJsonArray("values"))
                if (v.getAsString().startsWith("#")) tagged(packs, v.getAsString().substring(v.getAsString().indexOf(':') + 1), into); else into.add(v.getAsString());
        }
    }

    /** How a mob looks about: `reach:chance:rank` of its glance at players and the rank of its look around, -1 for none. */
    static String looks(Entity e) throws Exception {
        if (!(e instanceof Mob m)) return "-";
        Field goals = Mob.class.getDeclaredField("goalSelector"), at = net.minecraft.world.entity.ai.goal.LookAtPlayerGoal.class.getDeclaredField("lookAtType"),
            reach = net.minecraft.world.entity.ai.goal.LookAtPlayerGoal.class.getDeclaredField("lookDistance"), chance = net.minecraft.world.entity.ai.goal.LookAtPlayerGoal.class.getDeclaredField("probability");
        for (Field f : List.of(goals, at, reach, chance)) f.setAccessible(true);
        String glance = "0:0:-1";
        int around = -1;
        for (var g : ((net.minecraft.world.entity.ai.goal.GoalSelector) goals.get(m)).getAvailableGoals()) {
            if (g.getGoal() instanceof net.minecraft.world.entity.ai.goal.LookAtPlayerGoal l && at.get(l) == net.minecraft.world.entity.player.Player.class) glance = reach.get(l) + ":" + chance.get(l) + ":" + g.getPriority();
            if (g.getGoal() instanceof net.minecraft.world.entity.ai.goal.RandomLookAroundGoal) around = g.getPriority();
        }
        return glance + ":" + around;
    }

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        Field theUnsafe = sun.misc.Unsafe.class.getDeclaredField("theUnsafe");
        theUnsafe.setAccessible(true);
        unsafe = (sun.misc.Unsafe) theUnsafe.get(null);

        var packs = new MultiPackResourceManager(PackType.SERVER_DATA, List.of(ServerPacksSource.createVanillaPackSource()));
        LayeredRegistryAccess<RegistryLayer> layers = RegistryLayer.createRegistryAccess();
        var loaded = RegistryDataLoader.load(packs, layers.getAccessForLoading(RegistryLayer.WORLDGEN), RegistryDataLoader.WORLDGEN_REGISTRIES);
        RegistryAccess registries = layers.replaceFrom(RegistryLayer.WORLDGEN, loaded).compositeAccess();

        // A level nobody runs: only what an entity asks of one while it is made.
        ServerLevel level = (ServerLevel) unsafe.allocateInstance(ServerLevel.class);
        set(level, Level.class, "random", RandomSource.create(0L));
        set(level, Level.class, "threadSafeRandom", RandomSource.create(0L));
        set(level, Level.class, "registryAccess", registries);
        set(level, Level.class, "dimension", Level.OVERWORLD);
        set(level, Level.class, "dimensionTypeRegistration", registries.registryOrThrow(Registries.DIMENSION_TYPE).getHolderOrThrow(BuiltinDimensionTypes.OVERWORLD));
        set(level, Level.class, "profiler", (java.util.function.Supplier<Object>) () -> net.minecraft.util.profiling.InactiveProfiler.INSTANCE);
        set(level, Level.class, "damageSources", new net.minecraft.world.damagesource.DamageSources(registries));
        var data = new net.minecraft.world.level.storage.PrimaryLevelData(
            new net.minecraft.world.level.LevelSettings("", net.minecraft.world.level.GameType.CREATIVE, false, net.minecraft.world.Difficulty.NORMAL, true, new net.minecraft.world.level.GameRules(), net.minecraft.world.level.WorldDataConfiguration.DEFAULT),
            net.minecraft.world.level.levelgen.WorldOptions.defaultWithRandomSeed(), net.minecraft.world.level.storage.PrimaryLevelData.SpecialWorldProperty.NONE, Lifecycle.stable());
        set(level, Level.class, "levelData", data);
        set(level, ServerLevel.class, "serverLevelData", data);

        Object server = unsafe.allocateInstance(net.minecraft.server.dedicated.DedicatedServer.class);
        set(server, net.minecraft.server.MinecraftServer.class, "worldData", data);
        set(server, net.minecraft.server.MinecraftServer.class, "scoreboard", new net.minecraft.server.ServerScoreboard((net.minecraft.server.MinecraftServer) server));
        set(level, ServerLevel.class, "server", server);

        Set<String> undead = new HashSet<>(), raiders = new HashSet<>();
        tagged(packs, "undead", undead);
        tagged(packs, "raiders", raiders);
        List<String> rows = new ArrayList<>(), failed = new ArrayList<>();
        for (EntityType<?> type : BuiltInRegistries.ENTITY_TYPE) {
            String name = EntityType.getKey(type).getPath();
            // A marker is the server's own business: no client is ever told of one.
            if (!type.canSummon() && type != EntityType.FISHING_BOBBER || type == EntityType.MARKER) { rows.add(name); continue; }
            try {
                Entity e = type.create(level);
                if (e == null) { rows.add(name); continue; }
                e.setPos(8, 100, 8);
                CompoundTag tag = new CompoundTag();
                tag.putString("id", EntityType.getKey(type).toString());
                e.load(tag);
                var buf = new RegistryFriendlyByteBuf(Unpooled.buffer(), registries);
                var values = e.getEntityData().getNonDefaultValues();
                if (values != null) for (var v : values) v.write(buf);
                byte[] raw = new byte[buf.readableBytes()];
                buf.readBytes(raw);
                String told = "";
                if (e instanceof LivingEntity l) for (var a : l.getAttributes().getSyncableAttributes()) told += (told.isEmpty() ? "" : ",") + BuiltInRegistries.ATTRIBUTE.getId(a.getAttribute().value()) + ":" + a.getValue();
                int extra = 0;
                if (e.getAddEntityPacket(new ServerEntity(level, e, 1, false, p -> {})) instanceof ClientboundAddEntityPacket p) extra = p.getData();
                String nature = (e instanceof LivingEntity ? "l" : "") + (e instanceof Mob ? "m" : "") + (undead.contains(EntityType.getKey(type).toString()) ? "u" : "") + (e instanceof net.minecraft.world.entity.animal.Animal || e instanceof net.minecraft.world.entity.animal.WaterAnimal ? "a" : "") + (e instanceof net.minecraft.world.entity.npc.Npc ? "n" : "") + (e.isNoGravity() ? "f" : "") + (type.fireImmune() ? "i" : "")
                    + (e instanceof net.minecraft.world.entity.monster.Enemy ? "h" : "")
                    + (raiders.contains(EntityType.getKey(type).toString()) ? "r" : "");
                rows.add(name + " " + (nature.isEmpty() ? "-" : nature) + " " + type.getWidth() + " " + type.getHeight() + " " + type.clientTrackingRange() + " " + type.updateInterval() + " " + extra + " " + (told.isEmpty() ? "-" : told) + " " + (raw.length == 0 ? "-" : HexFormat.of().formatHex(raw)) + " " + type.getDimensions().eyeHeight() + " " + looks(e));
            } catch (Throwable t) {
                StackTraceElement at = t.getStackTrace().length > 0 ? t.getStackTrace()[0] : null;
                failed.add(name + ": " + t + " at " + at + (t.getStackTrace().length > 2 ? " < " + t.getStackTrace()[1] + " < " + t.getStackTrace()[2] : ""));
            }
        }
        failed.forEach(System.err::println);
        if (!failed.isEmpty()) { System.err.println(failed.size() + " kinds could not be made"); System.exit(1); }
        var offsets = new java.util.StringJoiner(", ");
        int start = 0;
        for (String row : rows) {
            offsets.add(Integer.toString(start));
            start += row.getBytes(java.nio.charset.StandardCharsets.UTF_8).length + 1;
        }
        offsets.add(Integer.toString(start));
        Files.writeString(Path.of(args[0]), """
                /// GENERATED by ../oracle/Entities.java from the 1.21.1 bytecode. Do not edit. @generated
                namespace mc_world

                /// Every kind of entity in the order of its number: `name nature width height range interval data
                /// attributes values eyes looks`, or the name alone for one no command makes or no client sees. Nature: `l` living, `m` a mob,
                /// `u` undead, `a` an animal of land or water, `n` a villager or trader, `f` floats, `i` fire does nothing to it,
                /// `h` an enemy, `r` a raider. `attributes` is `number:value,...` and `values` the
                /// entity data a client is told, in hex. `eyes` is how high they are, and `looks` how a mob looks about:
                /// `reach:chance:rank` of its glance at players, then the rank of its look around, -1 for none.
                ///
                /// @derived net/minecraft/server/level/ServerEntity.sendPairingData
                pub const ENTITY_KINDS_1211: str = "%s"

                /// Byte starts in protocol order, with a final sentinel for the last row.
                const ENTITY_KINDS_1211_AT: [u32; %d] = [%s]
                """.formatted(String.join("|", rows), rows.size() + 1, offsets));
        System.out.println(rows.size() + " kinds");
        System.exit(0);
    }
}
