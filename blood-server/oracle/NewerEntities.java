// Writes ../mc-world/newer_entities.blood: the kinds of entity later releases added, as Entities.java has 1.21.1's.
//   java -cp <the newest server's own inner jar>:<its bundled libraries>:<a folder of its data/ and assets/> NewerEntities.java <out.blood> <../mc-proto/newer_content.blood> <a folder of releases, each with its server.jar and generated/reports>
import com.google.gson.*;
import com.mojang.serialization.Lifecycle;
import io.netty.buffer.Unpooled;
import java.lang.reflect.Field;
import java.nio.file.*;
import java.util.*;
import java.util.regex.*;
import java.util.zip.ZipFile;
import net.minecraft.SharedConstants;
import net.minecraft.core.*;
import net.minecraft.core.registries.*;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.syncher.*;
import net.minecraft.resources.*;
import net.minecraft.server.*;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.tags.*;
import net.minecraft.util.*;
import net.minecraft.world.entity.*;
import net.minecraft.world.entity.ai.goal.*;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.*;
import net.minecraft.world.level.dimension.BuiltinDimensionTypes;
import net.minecraft.world.level.storage.*;

public class NewerEntities {
    static sun.misc.Unsafe unsafe;
    static void set(Object on, Class<?> in, String name, Object value) throws Exception { unsafe.putObject(on, unsafe.objectFieldOffset(in.getDeclaredField(name)), value); }

    /** The names in one of a release's registries, by number. */
    static List<String> names(Path release, String registry) throws Exception {
        var entries = JsonParser.parseString(Files.readString(release.resolve("generated/reports/registries.json"))).getAsJsonObject().getAsJsonObject("minecraft:" + registry).getAsJsonObject("entries");
        String[] out = new String[entries.size()];
        for (var e : entries.entrySet()) out[e.getValue().getAsJsonObject().get("protocol_id").getAsInt()] = e.getKey().substring("minecraft:".length());
        return List.of(out);
    }

    /** How a mob looks about: `reach:chance:rank` of its glance at players and the rank of its look around, -1 for none. */
    static String looks(Entity e) throws Exception {
        if (!(e instanceof Mob m)) return "-";
        Field goals = Mob.class.getDeclaredField("goalSelector"), at = LookAtPlayerGoal.class.getDeclaredField("lookAtType"), reach = LookAtPlayerGoal.class.getDeclaredField("lookDistance"), chance = LookAtPlayerGoal.class.getDeclaredField("probability");
        for (Field f : List.of(goals, at, reach, chance)) f.setAccessible(true);
        String glance = "0:0:-1";
        int around = -1;
        for (var g : ((GoalSelector) goals.get(m)).getAvailableGoals()) {
            if (g.getGoal() instanceof LookAtPlayerGoal l && at.get(l) == net.minecraft.world.entity.player.Player.class) glance = reach.get(l) + ":" + chance.get(l) + ":" + g.getPriority();
            if (g.getGoal() instanceof RandomLookAroundGoal) around = g.getPriority();
        }
        return glance + ":" + around;
    }

    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        Field theUnsafe = sun.misc.Unsafe.class.getDeclaredField("theUnsafe");
        theUnsafe.setAccessible(true);
        unsafe = (sun.misc.Unsafe) theUnsafe.get(null);

        // The first release to have each kind, by its data version.
        Path releases = Path.of(a[2]), ours = releases.resolve("1.21.1");
        Set<String> known = new HashSet<>(names(ours, "entity_type"));
        Map<Integer, List<String>> added = new TreeMap<>();
        try (var all = Files.list(releases)) {
            for (Path r : (Iterable<Path>) all::iterator) if (Files.exists(r.resolve("generated/reports/registries.json"))) try (var jar = new ZipFile(r.resolve("server.jar").toFile())) {
                int version = JsonParser.parseReader(new java.io.InputStreamReader(jar.getInputStream(jar.getEntry("version.json")))).getAsJsonObject().get("world_version").getAsInt();
                if (version > 3955) added.put(version, names(r, "entity_type"));
            }
        }
        Map<String, Integer> since = new LinkedHashMap<>();
        for (var r : added.entrySet()) for (String n : r.getValue()) if (!known.contains(n) && BuiltInRegistries.ENTITY_TYPE.containsKey(Identifier.withDefaultNamespace(n))) since.putIfAbsent(n, r.getKey());

        // 1.21.1's numbers for the attributes and items they are told with.
        Map<String, Integer> attributes = new HashMap<>(), items = new HashMap<>();
        for (String n : names(ours, "attribute")) attributes.put(n.substring(n.indexOf('.') + 1), attributes.size());
        for (String n : names(ours, "item")) items.put(n, items.size());
        Matcher newer = Pattern.compile("NEWER_ITEMS: str = \"([^\"]*)\"").matcher(Files.readString(Path.of(a[1])));
        newer.find();
        for (String n : newer.group(1).split("\\|")) items.put(n.split(":")[0], items.size());

        var packs = new net.minecraft.server.packs.resources.MultiPackResourceManager(net.minecraft.server.packs.PackType.SERVER_DATA, List.of(ServerPacksSource.createVanillaPackSource().fullResources()));
        LayeredRegistryAccess<RegistryLayer> layers = RegistryLayer.createRegistryAccess();
        var tags = TagLoader.loadTagsForExistingRegistries(packs, layers.getLayer(RegistryLayer.STATIC));
        var world = RegistryDataLoader.load(packs, TagLoader.buildUpdatedLookups(layers.getAccessForLoading(RegistryLayer.WORLD), tags), RegistryDataLoader.WORLD_REGISTRIES, Runnable::run).join();
        RegistryAccess registries = layers.replaceFrom(RegistryLayer.WORLD, world).compositeAccess();
        tags.forEach(t -> t.apply());
        BuiltInRegistries.DATA_COMPONENT_INITIALIZERS.build(registries).forEach(one -> one.apply());

        // A level nobody runs: only what an entity asks of one while it is made.
        ServerLevel level = (ServerLevel) unsafe.allocateInstance(ServerLevel.class);
        set(level, Level.class, "random", RandomSource.create(0L));
        set(level, Level.class, "registryAccess", registries);
        set(level, Level.class, "dimension", Level.OVERWORLD);
        set(level, Level.class, "dimensionTypeRegistration", registries.lookupOrThrow(Registries.DIMENSION_TYPE).getOrThrow(BuiltinDimensionTypes.OVERWORLD));
        set(level, Level.class, "damageSources", new net.minecraft.world.damagesource.DamageSources(registries));
        var data = new PrimaryLevelData(new LevelSettings("", GameType.CREATIVE, new LevelSettings.DifficultySettings(net.minecraft.world.Difficulty.NORMAL, false, false), true, WorldDataConfiguration.DEFAULT), PrimaryLevelData.SpecialWorldProperty.NONE, Lifecycle.stable());
        set(level, Level.class, "levelData", data);
        set(level, ServerLevel.class, "serverLevelData", data);
        Object server = unsafe.allocateInstance(net.minecraft.server.dedicated.DedicatedServer.class);
        set(server, MinecraftServer.class, "worldData", data);
        set(server, MinecraftServer.class, "registries", layers.replaceFrom(RegistryLayer.WORLD, world));
        set(level, ServerLevel.class, "server", server);
        var chunks = unsafe.allocateInstance(net.minecraft.server.level.ServerChunkCache.class);
        var seen = unsafe.allocateInstance(net.minecraft.server.level.ChunkMap.class);
        set(seen, net.minecraft.server.level.ChunkMap.class, "entityMap", new it.unimi.dsi.fastutil.ints.Int2ObjectOpenHashMap<>());
        set(chunks, net.minecraft.server.level.ServerChunkCache.class, "chunkMap", seen);
        set(level, ServerLevel.class, "chunkSource", chunks);

        List<String> rows = new ArrayList<>(), failed = new ArrayList<>(), untold = new ArrayList<>();
        for (var kind : since.entrySet()) {
            String name = kind.getKey();
            EntityType<?> type = BuiltInRegistries.ENTITY_TYPE.getValue(Identifier.withDefaultNamespace(name));
            if (!type.canSummon()) { rows.add(name); continue; }
            try {
                Entity e = type.create(level, EntitySpawnReason.COMMAND);
                e.setPos(8, 100, 8);
                CompoundTag tag = new CompoundTag();
                tag.putString("id", "minecraft:" + name);
                e.load(TagValueInput.create(ProblemReporter.DISCARDING, registries, tag));
                var buf = new RegistryFriendlyByteBuf(Unpooled.buffer(), registries);
                var values = e.getEntityData().getNonDefaultValues();
                if (values != null) for (var v : values) {
                    int serializer = EntityDataSerializers.getSerializedId(v.serializer());
                    // The numbers of the first nine types are 1.21.1's too; the server cannot say the others.
                    if (v.value() instanceof ItemStack stack) {
                        buf.writeByte(v.id());
                        buf.writeVarInt(serializer);
                        buf.writeVarInt(stack.getCount());
                        buf.writeVarInt(items.get(BuiltInRegistries.ITEM.getKey(stack.getItem()).getPath()));
                        buf.writeShort(0);
                    } else if (serializer <= 8) v.write(buf); else untold.add(name + " " + v.id() + "=" + v.value());
                }
                byte[] raw = new byte[buf.readableBytes()];
                buf.readBytes(raw);
                String told = "";
                if (e instanceof LivingEntity l) for (var one : l.getAttributes().getSyncableAttributes()) {
                    Integer number = attributes.get(BuiltInRegistries.ATTRIBUTE.getKey(one.getAttribute().value()).getPath());
                    if (number == null) untold.add(name + " " + one.getAttribute().getRegisteredName()); else told += (told.isEmpty() ? "" : ",") + number + ":" + one.getValue();
                }
                String nature = (e instanceof LivingEntity ? "l" : "") + (e instanceof Mob ? "m" : "") + (type.builtInRegistryHolder().is(EntityTypeTags.UNDEAD) ? "u" : "") + (e instanceof net.minecraft.world.entity.animal.Animal ? "a" : "") + (e.isNoGravity() ? "f" : "") + (type.fireImmune() ? "i" : "");
                rows.add(name + " " + (nature.isEmpty() ? "-" : nature) + " " + type.getWidth() + " " + type.getHeight() + " " + type.clientTrackingRange() + " " + type.updateInterval() + " 0 " + (told.isEmpty() ? "-" : told) + " " + (raw.length == 0 ? "-" : HexFormat.of().formatHex(raw)) + " " + type.getDimensions().eyeHeight() + " " + looks(e));
            } catch (Throwable t) {
                var at = t.getStackTrace();
                failed.add(name + ": " + t + (at.length > 2 ? " at " + at[0] + " < " + at[1] + " < " + at[2] : ""));
            }
        }
        failed.forEach(System.err::println);
        if (!failed.isEmpty()) { System.err.println(failed.size() + " kinds could not be made"); System.exit(1); }
        List<String> first = new ArrayList<>();
        since.forEach((n, v) -> first.add(v.toString()));
        var offsets = new java.util.StringJoiner(", ");
        int start = 0;
        for (String row : rows) {
            offsets.add(Integer.toString(start));
            start += row.getBytes(java.nio.charset.StandardCharsets.UTF_8).length + 1;
        }
        offsets.add(Integer.toString(start));
        Files.writeString(Path.of(a[0]), """
                /// GENERATED by ../oracle/NewerEntities.java from the bytecode of data version %d. Do not edit. @generated
                namespace mc_world

                /// The kinds of entity later releases added, numbered on from 1.21.1's, each as `ENTITY_KINDS_1211` has its own.
                ///
                /// @derived net/minecraft/world/entity/EntityTypes.<clinit>
                pub const NEWER_ENTITY_KINDS: str = "%s"

                /// Byte starts in protocol order, with a final sentinel for the last row.
                const NEWER_ENTITY_KINDS_AT: [u32; %d] = [%s]

                /// The data version of the first release that has each of them.
                ///
                /// @derived net/minecraft/core/registries/BuiltInRegistries.ENTITY_TYPE
                pub const NEWER_ENTITIES_SINCE: str = "%s"
                """.formatted(SharedConstants.getCurrentVersion().dataVersion().version(), String.join("|", rows), rows.size() + 1, offsets, String.join(" ", first)));
        System.out.println(rows.size() + " kinds; not told: " + untold);
        System.exit(0);
    }
}
